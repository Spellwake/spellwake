import { recoverRead } from "./recover-read";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import type { AccountSession } from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import type { ApplicationServices } from "../auth/services";

const REFRESH_LEAD_SECONDS = 60;
const REFRESH_FAILURE_COOLDOWN_MS = 30_000;
let pendingRefresh: Promise<string | null> | null = null;
let refreshCooldownUntil = 0;
const cachedBearers = new WeakMap<
  object,
  {
    subjectId: string;
    token: string;
    validUntilSeconds: number;
  }
>();

/** SDK identity only partitions requests; the API still authenticates the bearer. */
export async function ownerBearer(
  services: {
    auth: Pick<ApplicationServices["auth"], "getSession"> &
      Partial<Pick<ApplicationServices["auth"], "refreshSession">>;
  },
  expected: AccountSession,
): Promise<string> {
  const nowSeconds = Math.floor(Date.now() / 1000);
  const cached = cachedBearers.get(services.auth);
  if (
    cached &&
    cached.subjectId === expected.subjectId &&
    cached.validUntilSeconds > nowSeconds
  ) {
    return cached.token;
  }
  const current = await services.auth.getSession();
  if (
    current.error ||
    !current.data.session ||
    current.data.session.user.id !== expected.subjectId
  ) {
    cachedBearers.delete(services.auth);
    throw new Error("Sign in again to load your account.");
  }
  const session = current.data.session;
  const expiresAt = session.expires_at ?? null;
  if (
    expiresAt !== null &&
    expiresAt - nowSeconds <= REFRESH_LEAD_SECONDS &&
    Date.now() >= refreshCooldownUntil &&
    typeof services.auth.refreshSession === "function"
  ) {
    if (!pendingRefresh) {
      pendingRefresh = services.auth
        .refreshSession()
        .then((res) => {
          if (!res.error && res.data.session?.user.id === expected.subjectId) {
            const nextExp = res.data.session.expires_at ?? null;
            if (nextExp !== null && nextExp - nowSeconds > REFRESH_LEAD_SECONDS) {
              cachedBearers.set(services.auth, {
                subjectId: expected.subjectId,
                token: res.data.session.access_token,
                validUntilSeconds: nextExp - REFRESH_LEAD_SECONDS,
              });
            } else {
              cachedBearers.delete(services.auth);
            }
            return res.data.session.access_token;
          }
          refreshCooldownUntil = Date.now() + REFRESH_FAILURE_COOLDOWN_MS;
          return null;
        })
        .catch(() => {
          refreshCooldownUntil = Date.now() + REFRESH_FAILURE_COOLDOWN_MS;
          return null;
        })
        .finally(() => {
          pendingRefresh = null;
        });
    }
    const refreshed = await pendingRefresh;
    if (refreshed) return refreshed;
  }
  if (expiresAt !== null && expiresAt - nowSeconds > REFRESH_LEAD_SECONDS) {
    cachedBearers.set(services.auth, {
      subjectId: expected.subjectId,
      token: session.access_token,
      validUntilSeconds: Math.min(
        expiresAt - REFRESH_LEAD_SECONDS,
        nowSeconds + 30,
      ),
    });
  }
  return session.access_token;
}
export function useAccountSummary() {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  return useQuery({
    queryKey: ["account-summary", owner?.accountId, owner?.sessionId],
    enabled: owner !== null && services !== null,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to load your account.");
      const result = await services.api.account(
        await ownerBearer(services, owner),
        signal,
      );
      if (
        result.status !== "success" ||
        result.data.accountId !== owner.accountId
      )
        throw new Error("Your account could not be loaded.");
      return result.data;
    },
    staleTime: 45_000,
    refetchInterval: 120_000,
    refetchOnWindowFocus: false,
  });
}
/** The account's own profile art and whether it is a current supporter. */
export function useOwnProfile() {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  return useQuery({
    queryKey: ["own-profile", owner?.accountId, owner?.sessionId],
    enabled: owner !== null && services !== null,
    queryFn: async ({ signal }) => {
      if (!owner?.accountId || !services)
        throw new Error("Sign in to load your profile.");
      const result = await services.api.ownProfile(
        await ownerBearer(services, owner),
        owner.accountId,
        signal,
      );
      if (result.status !== "success")
        throw new Error("Your profile could not be loaded.");
      return result.data;
    },
    staleTime: 60_000,
    refetchOnWindowFocus: false,
  });
}
export function useDeckLibrary(enabled = true) {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  return useInfiniteQuery({
    ...recoverRead,
    queryKey: ["deck-library", owner?.accountId, owner?.sessionId],
    enabled: enabled && owner !== null && services !== null,
    initialPageParam: null as string | null,
    staleTime: 60_000,
    queryFn: async ({ signal, pageParam }) => {
      if (!owner || !services) throw new Error("Sign in to load your decks.");
      const result = await services.api.decks(
        await ownerBearer(services, owner),
        pageParam,
        signal,
      );
      if (result.status !== "success")
        throw new Error("Your decks could not be loaded.");
      return result.data;
    },
    getNextPageParam: (page) => page.nextCursor ?? undefined,
  });
}
