import { expect, test } from "bun:test";
import {
  authDestination,
  parseAuthReturn,
  NATIVE_AUTH_CALLBACK,
  browserAuthCallback,
} from "../auth/oauth";
import {
  AuthApiError,
  AuthRetryableFetchError,
  AuthSessionMissingError,
  createClient,
} from "@supabase/supabase-js";
import {
  canRevalidateSession,
  credentialFailure,
  recoveryDelay,
  createSessionFetch,
} from "../auth/session-recovery";
import { ApplicationApi } from "./application-api";
import { parsePublicConfiguration } from "../lib/public-config";
import {
  nativeDevOrigin,
  nativeSecurityOverlay,
  withNativeOverlay,
} from "../../scripts/native-config";

const publicValues = {
  VITE_SUPABASE_URL: "https://auth.example",
  VITE_APPLICATION_API_URL: "https://api.example",
  VITE_SUPABASE_PUBLISHABLE_KEY: "sb_publishable_synthetic_only",
};
test("only confirmed credential failures stop automatic recovery", () => {
  for (const error of [
    new AuthRetryableFetchError("offline", 0),
    new AuthApiError("busy", 429, undefined),
    new AuthApiError("unavailable", 503, undefined),
    new DOMException("timeout", "TimeoutError"),
  ])
    expect(credentialFailure(error)).toBe("unavailable");
  for (const error of [
    new AuthSessionMissingError(),
    new AuthApiError("invalid refresh", 400, "refresh_token_not_found"),
    new AuthApiError("unauthorized", 401, undefined),
    new AuthApiError("forbidden", 403, undefined),
  ])
    expect(credentialFailure(error)).toBe("rejected");
});

test("a session 503 suppresses automatic revalidation until explicit recovery", async () => {
  let calls = 0;
  const api = ApplicationApi.create("https://api.example", async () => {
    calls++;
    return Response.json(
      { status: "error", code: "unavailable", message: "Busy" },
      { status: 503 },
    );
  });
  expect(canRevalidateSession(undefined)).toBe(true);
  const previous = await api?.session("synthetic-bearer");
  expect(canRevalidateSession(previous)).toBe(false);
  expect(calls).toBe(1);
  // Manual Reconnect can submit immediately, independent of automatic events.
  await api?.session("synthetic-bearer");
  expect(calls).toBe(2);
  expect(canRevalidateSession({ status: "success", data: {} })).toBe(true);
});

test("session recovery backs off with jitter even after reaching the cap", () => {
  const attempts = [0, 1, 2, 3, 4, 1000];
  expect(attempts.map((n) => recoveryDelay(n, () => 0))).toEqual([
    2000, 4000, 8000, 16000, 24000, 24000,
  ]);
  expect(attempts.map((n) => recoveryDelay(n, () => 1))).toEqual([
    2500, 5000, 10000, 20000, 30000, 30000,
  ]);
});

test("only refresh requests get a deadline and caller cancellation still wins", async () => {
  const token = "https://auth.example/auth/v1/token?grant_type=";
  const controller = new AbortController();
  const init = { method: "POST", signal: controller.signal };
  const calls: (RequestInit | undefined)[] = [];
  const request = createSessionFetch(async (_, options) => {
    calls.push(options);
    return new Response();
  });
  await request(token + "pkce", init);
  await request("https://auth.example/auth/v1/otp", init);
  expect(calls[0]).toBe(init);
  expect(calls[1]).toBe(init);
  await request(token + "refresh_token", init);
  const bounded = calls[2];
  expect(bounded?.signal).not.toBe(controller.signal);
  expect(bounded?.signal?.aborted).toBe(false);
  expect(bounded?.method).toBe("POST");
  controller.abort();
  expect(bounded?.signal?.aborted).toBe(true);
  await request(new Request(token + "refresh_token", init));
  expect(calls[3]?.signal?.aborted).toBe(true);
});

test("temporary refresh responses take the SDK retry path while rejections pass through", async () => {
  const token = "https://auth.example/auth/v1/token?grant_type=";
  for (const status of [408, 429, 503]) {
    const request = createSessionFetch(
      async () => new Response(null, { status }),
    );
    await expect(request(token + "refresh_token")).rejects.toThrow(
      "temporarily unavailable",
    );
    expect((await request(token + "pkce")).status).toBe(status);
  }
  const rejected = createSessionFetch(
    async () => new Response(null, { status: 401 }),
  );
  expect((await rejected(token + "refresh_token")).status).toBe(401);
});

test("a match survives the provider return without allowing arbitrary redirects", () => {
  const match = "/match?match=00000000-0000-4000-8000-000000000001";
  const callback = new URL(NATIVE_AUTH_CALLBACK);
  callback.searchParams.set("code", "synthetic_code");
  callback.searchParams.set("sb_flow_id", "a".repeat(32));
  callback.searchParams.set("next", match);
  expect(parseAuthReturn(callback.href, NATIVE_AUTH_CALLBACK)?.next).toBe(
    match,
  );
  for (const invalid of [
    "/match?match=invalid",
    "/" + match,
    match + "&other=1",
    match + "#fragment",
    match + "&match=2",
    "https://example.org" + match,
  ])
    expect(authDestination(invalid)).toBe("/collection");
});

test("one public config supplies exact CSP origins without keys or wildcard development access", () => {
  expect(parsePublicConfiguration({}).status).toBe("unconfigured");
  expect(
    parsePublicConfiguration({ VITE_SUPABASE_URL: "https://auth.example" })
      .status,
  ).toBe("invalid");
  expect(
    parsePublicConfiguration({
      ...publicValues,
      VITE_SUPABASE_URL: "https://auth.example;script-src",
    }).status,
  ).toBe("invalid");
  expect(
    parsePublicConfiguration({
      ...publicValues,
      VITE_SUPABASE_URL: "https://*.example.com",
    }).status,
  ).toBe("invalid");
  const selected = parsePublicConfiguration(publicValues);
  expect(selected.status).toBe("ready");
  if (selected.status !== "ready") return;
  const overlay = nativeSecurityOverlay(
    "default-src 'self'; connect-src 'self' blob: ipc: http://ipc.localhost https://api.scryfall.com",
    selected.config,
    nativeDevOrigin("192.168.1.4"),
  );
  const text = JSON.stringify(overlay);
  expect(text).not.toContain(publicValues.VITE_SUPABASE_PUBLISHABLE_KEY);
  expect(overlay.app.security.csp).toContain(
    "https://api.scryfall.com https://auth.example https://api.example",
  );
  expect(overlay.app.security.devCsp).toContain(
    "http://192.168.1.4:6204 ws://192.168.1.4:6204",
  );
  expect(overlay.app.security.devCsp).not.toContain("http: ws:");
  expect(
    withNativeOverlay(
      ["build", "--config", "release.json", "--", "--locked"],
      overlay,
    ).slice(-2),
  ).toEqual(["--", "--locked"]);
  expect(withNativeOverlay(["android", "build"], overlay).slice(0, 3)).toEqual([
    "android",
    "build",
    "--config",
  ]);
});
test("callbacks require exact target, one PKCE flow and code, and bounded safe return destinations", () => {
  const flow = "a".repeat(32);
  const code = "synthetic_code";
  const callback =
    NATIVE_AUTH_CALLBACK + `?code=${code}&sb_flow_id=${flow}&next=%2Fcosmetics`;
  expect(parseAuthReturn(callback, NATIVE_AUTH_CALLBACK)).toEqual({
    code,
    flowId: flow,
    next: "/cosmetics",
  });
  for (const url of [
    callback.replace("://auth/", "://evil/"),
    callback + "&code=other",
    callback.replace(flow, "invalid"),
    callback + "#access_token=synthetic",
    NATIVE_AUTH_CALLBACK + "?code=unsolicited",
  ])
    expect(parseAuthReturn(url, NATIVE_AUTH_CALLBACK)).toBeNull();
  expect(
    parseAuthReturn(
      callback.replace("%2Fcosmetics", "https://evil.example"),
      NATIVE_AUTH_CALLBACK,
    )?.next,
  ).toBe("/collection");
  expect(browserAuthCallback("https://app.example", "/play/")).toBe(
    "https://app.example/play/auth/callback",
  );
});
test("the pinned SDK creates independent verifier slots and redirects with in-memory protocol storage", async () => {
  // This protocol-only test uses SDK memory. Production persistence requires
  // real Web Locks and is exercised by the controlled browser qualification.
  const client = createClient(
    publicValues.VITE_SUPABASE_URL,
    publicValues.VITE_SUPABASE_PUBLISHABLE_KEY,
    {
      auth: {
        flowType: "pkce",
        persistSession: false,
        autoRefreshToken: false,
        experimental: { appendPkceFlowIdToRedirects: true },
      },
    },
  );
  const first = await client.auth.signInWithOAuth({
    provider: "google",
    options: { redirectTo: NATIVE_AUTH_CALLBACK, skipBrowserRedirect: true },
  });
  const second = await client.auth.signInWithOAuth({
    provider: "discord",
    options: { redirectTo: NATIVE_AUTH_CALLBACK, skipBrowserRedirect: true },
  });
  expect(first.error).toBeNull();
  expect(second.error).toBeNull();
  const firstUrl = new URL(first.data.url!);
  const secondUrl = new URL(second.data.url!);
  const firstReturn = new URL(firstUrl.searchParams.get("redirect_to")!);
  const secondReturn = new URL(secondUrl.searchParams.get("redirect_to")!);
  expect(firstReturn.searchParams.get("sb_flow_id")).toMatch(/^[a-f0-9]{32}$/);
  expect(firstReturn.searchParams.get("sb_flow_id")).not.toBe(
    secondReturn.searchParams.get("sb_flow_id"),
  );
  expect(firstUrl.searchParams.get("code_challenge_method")).toBe("s256");
});
