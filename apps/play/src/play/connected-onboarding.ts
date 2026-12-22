import { useCallback, useMemo } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  claimStarterDeckResponseSchema,
  onboardingStatusSchema,
  saveOnboardingReferralResponseSchema,
  type ClaimStarterDeckResponse,
  type FoundationsHalfColor,
  type OnboardingReferralSource,
  type OnboardingStatus,
  type SaveOnboardingReferralResponse,
} from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { friendlyErrorMessage, friendlyFailMessage } from "../lib/friendly-errors";

export type OnboardingQueryState =
  | { readonly status: "idle" | "loading" | "unavailable" }
  | { readonly status: "ready"; readonly data: OnboardingStatus };

/**
 * Connected onboarding & Welcome Milestone state for the signed-in account.
 * Also syncs starter/daily quests and evaluates newly unlocked Welcome Milestones.
 */
export function useConnectedOnboarding(): {
  readonly state: OnboardingQueryState;
  readonly claimStarterDeck: (
    colors: readonly [FoundationsHalfColor, FoundationsHalfColor],
  ) => Promise<ClaimStarterDeckResponse | null>;
  readonly isClaimingStarterDeck: boolean;
  readonly saveReferral: (input: {
    howHeard?: OnboardingReferralSource | null;
    detail?: string | null;
  }) => Promise<SaveOnboardingReferralResponse | null>;
  readonly isSavingReferral: boolean;
} {
  const queryClient = useQueryClient();
  const { state, services } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  const owner = useMemo(
    () =>
      session?.accountId ? { ...session, accountId: session.accountId } : null,
    [session],
  );

  const query = useQuery({
    queryKey: ["onboarding", owner?.accountId, owner?.sessionId],
    enabled: !!owner && !!services,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Account required.");
      const res = await services.api.onboarding(
        await ownerBearer(services, owner),
        signal,
      );
      if (res.status !== "success") throw new Error("Onboarding unavailable.");
      return onboardingStatusSchema.parse(res.data);
    },
  });

  const claimMutation = useMutation({
    mutationFn: async (
      colors: readonly [FoundationsHalfColor, FoundationsHalfColor],
    ) => {
      if (!owner || !services)
        throw new Error("Sign in again to claim your starter decks.");
      const res = await services.api.claimStarterDeck(
        await ownerBearer(services, owner),
        colors,
      );
      if (res.status !== "success") {
        throw new Error(
          res.status === "fail"
            ? friendlyFailMessage(res.data, "Couldn’t claim starter deck.")
            : friendlyErrorMessage(res.message, "Couldn’t claim starter deck."),
        );
      }
      return claimStarterDeckResponseSchema.parse(res.data);
    },
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["onboarding"] }),
        queryClient.invalidateQueries({ queryKey: ["daily-quests"] }),
        queryClient.invalidateQueries({ queryKey: ["deck-library"] }),
        queryClient.invalidateQueries({ queryKey: ["economy-inventory"] }),
      ]);
    },
  });

  const referralMutation = useMutation({
    mutationFn: async (input: {
      howHeard?: OnboardingReferralSource | null;
      detail?: string | null;
    }) => {
      if (!owner || !services)
        throw new Error("Sign in again to finish onboarding.");
      const res = await services.api.saveOnboardingReferral(
        await ownerBearer(services, owner),
        input,
      );
      if (res.status !== "success") {
        throw new Error(
          res.status === "fail"
            ? friendlyFailMessage(res.data, "Couldn’t finish onboarding.")
            : friendlyErrorMessage(res.message, "Couldn’t finish onboarding."),
        );
      }
      return saveOnboardingReferralResponseSchema.parse(res.data);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: ["onboarding"] });
    },
  });

  const claimStarterDeck = useCallback(
    (colors: readonly [FoundationsHalfColor, FoundationsHalfColor]) =>
      claimMutation.mutateAsync(colors),
    [claimMutation],
  );

  const saveReferral = useCallback(
    (input: {
      howHeard?: OnboardingReferralSource | null;
      detail?: string | null;
    }) => referralMutation.mutateAsync(input),
    [referralMutation],
  );

  const queryState: OnboardingQueryState = !owner || !services
    ? { status: "idle" }
    : query.isPending
      ? { status: "loading" }
      : query.data
        ? { status: "ready", data: query.data }
        : { status: "unavailable" };

  return {
    state: queryState,
    claimStarterDeck,
    isClaimingStarterDeck: claimMutation.isPending,
    saveReferral,
    isSavingReferral: referralMutation.isPending,
  };
}
