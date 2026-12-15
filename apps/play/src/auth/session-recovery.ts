import {
  isAuthApiError,
  isAuthSessionMissingError,
} from "@supabase/supabase-js";

/** A failed read does not prove that the saved account signed out. */
export function credentialFailure(error: unknown): "unavailable" | "rejected" {
  if (isAuthSessionMissingError(error)) return "rejected";
  if (isAuthApiError(error) && [400, 401, 403].includes(error.status))
    return "rejected";
  return "unavailable";
}

export function recoveryDelay(attempt: number): number {
  return Math.min(30_000, 2_000 * 2 ** Math.min(attempt, 4));
}

/** Bound each token refresh. The SDK owns refresh retries and token rotation.
 * Leave OAuth code exchange, OTP and every other request untouched. */
export function createSessionFetch(
  transport: (
    input: RequestInfo | URL,
    init?: RequestInit,
  ) => Promise<Response> = fetch,
): typeof fetch {
  async function request(input: RequestInfo | URL, init?: RequestInit) {
    const url = new URL(input instanceof Request ? input.url : input);
    if (
      !url.pathname.endsWith("/auth/v1/token") ||
      url.searchParams.get("grant_type") !== "refresh_token"
    )
      return transport(input, init);

    const signal =
      init?.signal ?? (input instanceof Request ? input.signal : null);
    const deadline = AbortSignal.timeout(10_000);
    const response = await transport(input, {
      ...init,
      signal: signal ? AbortSignal.any([signal, deadline]) : deadline,
    });
    // The SDK can erase an expired session on a non-retryable HTTP error.
    // A rate limit or gateway timeout is never a credential verdict.
    if (
      response.status === 408 ||
      response.status === 429 ||
      response.status >= 500
    )
      throw new Error("Session refresh temporarily unavailable");
    return response;
  }
  return Object.assign(request, fetch);
}
