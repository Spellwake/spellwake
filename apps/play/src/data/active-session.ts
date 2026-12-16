import { useQuery } from "@tanstack/react-query";
import type { ActiveSessionResponse } from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "./account";

export function useActiveSession(enabled: boolean, fresh = false) {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  return useQuery<ActiveSessionResponse | null>({
    queryKey: ["my-active-session", owner?.accountId],
    enabled: enabled && !!owner && !!services,
    staleTime: 15_000,
    refetchOnMount: fresh ? "always" : true,
    retry: 1,
    refetchOnWindowFocus: true,
    refetchInterval: (query) =>
      query.state.data?.activeMatch ? 10_000 : false,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.readMyActiveSession(
        await ownerBearer(services, owner),
        signal,
      );
      // A dropped read can hide Rejoin on launch or after reconnecting.
      // Retry the read once, never a rejected session or a game action.
      if (res.status === "error") throw new Error("Table check unavailable");
      return res.status === "success" ? res.data : null;
    },
  });
}
