import type { ApiResponse } from "../data/application-api";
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

/** During an outage only the recovery timer, a new token, or a manual
 * reconnect should trigger another check. */
export function canRevalidateSession(previous: ApiResponse<unknown> | undefined) {
  return previous?.status !== "error";
}

/** Spread automatic reconnects even once every client has reached the cap. */
export function recoveryDelay(attempt: number, random = Math.random): number {
  const floor = Math.min(24_000, 2_000 * 2 ** Math.min(attempt, 4));
  return Math.round(floor * (1 + random() * 0.25));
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
