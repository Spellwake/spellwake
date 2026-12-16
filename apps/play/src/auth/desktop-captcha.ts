import { publicOrigin } from "../lib/public-config";

export const NATIVE_CAPTCHA_CALLBACK = "com.spellwake.client://auth/captcha";
export const DEFAULT_DESKTOP_CHALLENGE_ORIGIN = "https://app.spellwake.com";

const NONCE_PATTERN = /^[a-f0-9]{32}$/;
const TOKEN_PATTERN = /^[A-Za-z0-9._~+/=-]{1,4096}$/;

/** Generate a single-use 128-bit correlation nonce for a desktop Turnstile handoff. */
export function createDesktopCaptchaNonce(): string {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export function isValidDesktopCaptchaNonce(
  value: string | null | undefined,
): value is string {
  return typeof value === "string" && NONCE_PATTERN.test(value);
}

/** Build the browser challenge URL on the canonical web origin (no email/PII in URL). */
export function desktopChallengeUrl(
  webOrigin: string,
  nonce: string,
): string | null {
  const origin = publicOrigin(webOrigin);
  if (!origin || !isValidDesktopCaptchaNonce(nonce)) return null;
  const url = new URL("/auth/desktop-challenge", origin);
  url.searchParams.set("nonce", nonce);
  return url.href;
}

/** Build the deep link returning a single-use Turnstile token to the desktop app. */
export function desktopCaptchaReturnUrl(
  nonce: string,
  token: string,
): string | null {
  if (!isValidDesktopCaptchaNonce(nonce) || !TOKEN_PATTERN.test(token)) {
    return null;
  }
  const url = new URL(NATIVE_CAPTCHA_CALLBACK);
  url.searchParams.set("nonce", nonce);
  url.searchParams.set("token", token);
  return url.href;
}

export type DesktopCaptchaReturn = { nonce: string; token: string };

/** Strictly validate a Turnstile deep-link callback returned to the native desktop host. */
export function parseDesktopCaptchaReturn(
  raw: string,
): DesktopCaptchaReturn | null {
  if (raw.length > 8192) return null;
  try {
    const url = new URL(raw);
    const target = new URL(NATIVE_CAPTCHA_CALLBACK);
    if (
      url.protocol !== target.protocol ||
      url.host !== target.host ||
      url.pathname !== target.pathname ||
      url.username ||
      url.password ||
      url.hash
    ) {
      return null;
    }
    for (const key of url.searchParams.keys()) {
      if (
        !["nonce", "token"].includes(key) ||
        url.searchParams.getAll(key).length !== 1
      ) {
        return null;
      }
    }
    const nonce = url.searchParams.get("nonce");
    const token = url.searchParams.get("token");
    if (!isValidDesktopCaptchaNonce(nonce) || !token || !TOKEN_PATTERN.test(token)) {
      return null;
    }
    return { nonce, token };
  } catch {
    return null;
  }
}

export type PendingDesktopCaptcha = {
  promise: Promise<string | null>;
  cancel: () => void;
};

/**
 * Open the canonical web Turnstile challenge in the system browser and wait for the
 * single-use token to return via `com.spellwake.client://auth/captcha`.
 */
export function requestDesktopCaptchaToken(
  webOrigin = DEFAULT_DESKTOP_CHALLENGE_ORIGIN,
  timeoutMs = 120_000,
): PendingDesktopCaptcha {
  const nonce = createDesktopCaptchaNonce();
  const challenge = desktopChallengeUrl(webOrigin, nonce);
  let settled = false;
  let unlisten: (() => void) | undefined;
  let timer: number | undefined;
  let resolvePromise: ((token: string | null) => void) | null = null;

  const finish = (token: string | null): void => {
    if (settled) return;
    settled = true;
    if (timer !== undefined) window.clearTimeout(timer);
    const stop = unlisten;
    unlisten = undefined;
    stop?.();
    resolvePromise?.(token);
  };

  const promise = new Promise<string | null>((resolve) => {
    resolvePromise = resolve;
    if (!challenge) {
      finish(null);
      return;
    }
    timer = window.setTimeout(() => finish(null), timeoutMs);
    void (async () => {
      try {
        const [{ onOpenUrl }, { openUrl }] = await Promise.all([
          import("@tauri-apps/plugin-deep-link"),
          import("@tauri-apps/plugin-opener"),
        ]);
        if (settled) return;
        const stop = await onOpenUrl((urls) => {
          for (const raw of urls) {
            const parsed = parseDesktopCaptchaReturn(raw);
            if (parsed && parsed.nonce === nonce) {
              finish(parsed.token);
              return;
            }
          }
        });
        if (settled) {
          stop();
          return;
        }
        unlisten = stop;
        await openUrl(challenge);
      } catch {
        console.warn("native_auth code=desktop_captcha_unavailable");
        finish(null);
      }
    })();
  });

  return { promise, cancel: () => finish(null) };
}
