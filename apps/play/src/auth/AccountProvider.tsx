import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  useRef,
  type ReactNode,
} from "react";
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import type { AccountSession } from "@spellwake/application-contracts";
import { clearBakedCardCache } from "../custom-cards/baked-card-cache";
import type { ApiResponse } from "../data/application-api";
import { clearCustomArtCache } from "../data/custom-art-cache";
import {
  canRevalidateSession,
  credentialFailure,
  recoveryDelay,
} from "./session-recovery";
import { forgetTable } from "../pwa/last-table";
import {
  defaultApplicationServices,
  type ApplicationServices,
  type ServicesState,
} from "./services";

type AccountState =
  | { status: "unconfigured" }
  | { status: "loading" }
  | { status: "signed_out" }
  | { status: "rejected" }
  | { status: "unavailable"; pending: boolean; reconnect: () => void }
  | { status: "ready"; session: AccountSession };
type AccountContextValue = {
  state: AccountState;
  services: ApplicationServices | null;
  refresh: () => Promise<void>;
  isCurrentSession: (expected: AccountSession) => boolean;
};
// Fast Refresh can replace consumers while the mounted router still has the
// previous provider. Share only context identity across updates, never session data.
const createAccountContext = () => createContext<AccountContextValue | null>(null);
const AccountContext: ReturnType<typeof createAccountContext> =
  import.meta.hot?.data.accountContext ?? createAccountContext();
if (import.meta.hot) import.meta.hot.data.accountContext = AccountContext;

/**
 * Extract a non-authoritative `(sub, session_id)` key from a Supabase JWT
 * solely to distinguish same-session access-token rotation (`TOKEN_REFRESHED`)
 * from a sign-out or account/session switch. Never grants authority: `/v1/session`
 * still revalidates every rotated token.
 */
function tokenSessionIdentity(bearer: string | null): string | null {
  if (!bearer) return null;
  const parts = bearer.split(".");
  if (parts.length !== 3 || !parts[1]) return null;
  try {
    const base64 = parts[1].replace(/-/g, "+").replace(/_/g, "/");
    const padded = base64.padEnd(Math.ceil(base64.length / 4) * 4, "=");
    const payload = JSON.parse(atob(padded)) as {
      sub?: unknown;
      session_id?: unknown;
    };
    if (typeof payload.sub !== "string" || !payload.sub) return null;
    if (typeof payload.session_id !== "string" || !payload.session_id) {
      return null;
    }
    return `${payload.sub}:${payload.session_id}`;
  } catch {
    return null;
  }
}

function AccountSessionProvider({
  services,
  children,
}: {
  services: ApplicationServices;
  children: ReactNode;
}) {
  const queries = useQueryClient();
  const authorityGeneration = useRef(0);
  const credentialPending = useRef(false);
  const bearerRef = useRef<string | null>(null);
  const retryRead = useRef<(() => void) | null>(null);
  const [readIssue, setReadIssue] = useState<{
    status: "unavailable" | "rejected" | "retrying";
  } | null>(null);
  const [credential, setCredential] = useState<{
    initialized: boolean;
    bearer: string | null;
    generation: number;
  }>({ initialized: false, bearer: null, generation: 0 });
  useEffect(() => {
    let alive = true;
    let observed = 0;
    let slowRead: number | undefined;
    let installed: { bearer: string | null; identity: string | null } | null =
      null;
    const apply = (bearer: string | null) => {
      if (!alive) return;
      credentialPending.current = false;
      const identity = tokenSessionIdentity(bearer);
      if (installed?.bearer === bearer) {
        // The SDK repeats SIGNED_IN when another window recovers the same
        // credential. Recheck authority without unmounting unsaved drafts.
        const queryKey = ["account-session", authorityGeneration.current];
        // Repeated SDK notifications must not bypass outage backoff.
        const previous =
          queries.getQueryData<ApiResponse<AccountSession>>(queryKey);
        if (canRevalidateSession(previous))
          void queries.invalidateQueries({ queryKey }, { cancelRefetch: false });
        return;
      }
      if (
        installed !== null &&
        installed.identity !== null &&
        identity !== null &&
        installed.identity === identity
      ) {
        // Routine Supabase JWT rotation (TOKEN_REFRESHED) for the exact same
        // user and auth session. Update the bearer and revalidate `/v1/session`
        // in the background without wiping React Query caches or flashing the UI.
        installed = { bearer, identity };
        bearerRef.current = bearer;
        setCredential((current) => ({ ...current, initialized: true, bearer }));
        void queries.invalidateQueries({
          queryKey: ["account-session", authorityGeneration.current],
        });
        return;
      }
      installed = { bearer, identity };
      bearerRef.current = bearer;
      const generation = ++authorityGeneration.current;
      // Cancel before clearing so an old user's in-flight response cannot
      // repopulate an owner cache after a sign-out or session change.
      void queries.cancelQueries();
      queries.clear();
      clearCustomArtCache();
      void clearBakedCardCache();
      setCredential({
        initialized: true,
        bearer,
        generation,
      });
    };
    const readCredential = async () => {
      const attempt = ++observed;
      window.clearTimeout(slowRead);
      // The SDK can still be retrying its initial refresh before the first
      // account request. Show recovery without queueing a competing refresh.
      slowRead = window.setTimeout(() => {
        if (alive && observed === attempt) setReadIssue({ status: "retrying" });
      }, 10_000);
      try {
        const result = await services.auth.getSession();
        if (!alive || observed !== attempt) return;
        if (result.error) {
          credentialPending.current = true;
          setReadIssue({ status: credentialFailure(result.error) });
          return;
        }
        setReadIssue(null);
        apply(result.data.session?.access_token ?? null);
      } catch (error) {
        if (!alive || observed !== attempt) return;
        credentialPending.current = true;
        console.warn("account_auth code=credential_read_failed");
        setReadIssue({ status: credentialFailure(error) });
      } finally {
        if (observed === attempt) window.clearTimeout(slowRead);
      }
    };
    retryRead.current = () => {
      setReadIssue({ status: "retrying" });
      void readCredential();
    };
    const { data } = services.auth.onAuthStateChange((_event, session) => {
      // SDK event payloads can arrive after a replacement has persisted.
      // Invalidate old continuations synchronously; re-read outside the SDK
      // callback's promise to avoid awaiting a lock it may still hold.
      if (installed && installed.bearer !== (session?.access_token ?? null))
        credentialPending.current = true;
      void readCredential();
    });
    const persistenceChanged = () => {
      credentialPending.current = true;
      void readCredential();
    };
    const storageChanged = (event: StorageEvent) => {
      if (
        event.key === null ||
        event.key === services.persistence.key ||
        event.key?.startsWith(
          `spellwake.auth-retired.v1:${services.persistence.key}:`,
        )
      )
        persistenceChanged();
    };
    window.addEventListener(
      services.persistence.changeEvent,
      persistenceChanged,
    );
    window.addEventListener("storage", storageChanged);
    void readCredential();
    return () => {
      alive = false;
      window.clearTimeout(slowRead);
      retryRead.current = null;
      authorityGeneration.current++;
      data.subscription.unsubscribe();
      credentialPending.current = true;
      window.removeEventListener(
        services.persistence.changeEvent,
        persistenceChanged,
      );
      window.removeEventListener("storage", storageChanged);
    };
  }, [services, queries]);
  const canonical = useQuery({
    queryKey: ["account-session", credential.generation],
    enabled: !readIssue && credential.initialized && credential.bearer !== null,
    queryFn: ({ signal }) =>
      services.api.session(
        bearerRef.current ?? credential.bearer ?? "",
        signal,
      ),
    retry: false,
    staleTime: 0,
    refetchOnWindowFocus: (query) => canRevalidateSession(query.state.data),
    // Revalidate on a spread-out timer below, independently of owner reads.
    refetchOnReconnect: false,
  });
  const { refetch } = canonical;
  const reconnect = useCallback(() => {
    if (readIssue?.status === "unavailable") retryRead.current?.();
    else if (!readIssue) void refetch({ cancelRefetch: false });
  }, [readIssue, refetch]);
  useEffect(() => {
    if (!credential.bearer || readIssue || canonical.data?.status !== "success") return;
    let timer: number | undefined;
    const online = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(reconnect, 250 + Math.random() * 1_750);
    };
    window.addEventListener("online", online);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("online", online);
    };
  }, [credential.generation, credential.bearer, canonical.data?.status, readIssue, reconnect]);
  let state: AccountState;
  if (readIssue?.status === "rejected") state = { status: "rejected" };
  else if (readIssue)
    state = {
      status: "unavailable",
      pending: readIssue.status === "retrying",
      reconnect,
    };
  else if (!credential.initialized) state = { status: "loading" };
  else if (!credential.bearer) state = { status: "signed_out" };
  else if (canonical.isPending && !canonical.isPaused)
    state = { status: "loading" };
  else if (canonical.data?.status === "success")
    state = { status: "ready", session: canonical.data.data };
  else if (
    canonical.data?.status === "fail" &&
    canonical.data.data["session"] === "unauthorized"
  )
    state = { status: "rejected" };
  else
    state = { status: "unavailable", pending: canonical.isFetching, reconnect };

  // The API returns a typed error as data. React Query's exception retries
  // alone cannot recover it. Retry only while access is unconfirmed.
  const failures = useRef(0);
  useEffect(() => {
    if (state.status === "signed_out") forgetTable();
  }, [state.status]);
  const unavailable = state.status === "unavailable";
  const pending = state.status === "unavailable" && state.pending;
  useEffect(() => {
    if (!unavailable) {
      failures.current = 0;
      return;
    }
    if (pending) return;
    const retry = () => {
      failures.current++;
      reconnect();
    };
    const timer = window.setTimeout(retry, recoveryDelay(failures.current));
    // Both SDK and canonical outages use the timer. Manual Reconnect stays immediate.
    return () => window.clearTimeout(timer);
  }, [
    unavailable,
    pending,
    reconnect,
    readIssue,
    credential.generation,
    canonical.dataUpdatedAt,
  ]);
  const value: AccountContextValue = {
    state,
    services,
    refresh: async () => {
      await canonical.refetch();
    },
    // SDK events invalidate old continuations synchronously, before React's
    // next render. This fence never establishes account authority itself.
    isCurrentSession: (expected) =>
      !credentialPending.current &&
      authorityGeneration.current === credential.generation &&
      state.status === "ready" &&
      state.session.subjectId === expected.subjectId &&
      state.session.sessionId === expected.sessionId &&
      state.session.accountId === expected.accountId,
  };
  return (
    <AccountContext.Provider value={value}>{children}</AccountContext.Provider>
  );
}

/** One client/cache root serves both browser and the native WebView. */
export function AccountProvider({
  children,
  configuration,
}: {
  children: ReactNode;
  configuration?: ServicesState;
}) {
  const [queries] = useState(
    () =>
      new QueryClient({
        defaultOptions: {
          queries: {
            retry: false,
            retryDelay: (attempt) =>
              Math.floor(Math.random() * Math.min(30_000, 1_000 * 2 ** attempt)),
            gcTime: 10 * 60_000,
            refetchOnWindowFocus: false,
          },
        },
      }),
  );
  const services = useMemo(
    () => configuration ?? defaultApplicationServices(),
    [configuration],
  );
  return (
    <QueryClientProvider client={queries}>
      {services.status === "ready" ? (
        <AccountSessionProvider services={services.services}>
          {children}
        </AccountSessionProvider>
      ) : (
        <AccountContext.Provider
          value={{
            state: { status: "unconfigured" },
            services: null,
            refresh: async () => {},
            isCurrentSession: () => false,
          }}
        >
          {children}
        </AccountContext.Provider>
      )}
    </QueryClientProvider>
  );
}

export function useAccount(): AccountContextValue {
  const value = useContext(AccountContext);
  if (!value) throw new Error("AccountProvider is required.");
  return value;
}
