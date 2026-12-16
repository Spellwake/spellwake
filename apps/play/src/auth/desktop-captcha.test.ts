import { describe, expect, test } from "bun:test";
import {
  createDesktopCaptchaNonce,
  DEFAULT_DESKTOP_CHALLENGE_ORIGIN,
  desktopCaptchaReturnUrl,
  desktopChallengeUrl,
  isValidDesktopCaptchaNonce,
  NATIVE_CAPTCHA_CALLBACK,
  parseDesktopCaptchaReturn,
} from "./desktop-captcha";

describe("desktop Turnstile captcha handoff", () => {
  test("creates valid 32-hex nonces", () => {
    const first = createDesktopCaptchaNonce();
    const second = createDesktopCaptchaNonce();
    expect(isValidDesktopCaptchaNonce(first)).toBe(true);
    expect(isValidDesktopCaptchaNonce(second)).toBe(true);
    expect(first).not.toBe(second);
  });

  test("builds and rejects challenge URLs strictly", () => {
    const nonce = "0123456789abcdef0123456789abcdef";
    expect(desktopChallengeUrl(DEFAULT_DESKTOP_CHALLENGE_ORIGIN, nonce)).toBe(
      `https://app.spellwake.com/auth/desktop-challenge?nonce=${nonce}`,
    );
    expect(desktopChallengeUrl("http://127.0.0.1:6204", nonce)).toBe(
      `http://127.0.0.1:6204/auth/desktop-challenge?nonce=${nonce}`,
    );
    expect(desktopChallengeUrl("http://evil.example", nonce)).toBeNull();
    expect(desktopChallengeUrl(DEFAULT_DESKTOP_CHALLENGE_ORIGIN, "bad")).toBeNull();
  });

  test("round-trips valid deep-link captcha callbacks", () => {
    const nonce = "abcdef0123456789abcdef0123456789";
    const token = "0.abcDEF_123-456.xyz+789/==";
    const url = desktopCaptchaReturnUrl(nonce, token);
    expect(url).not.toBeNull();
    expect(url!.startsWith(`${NATIVE_CAPTCHA_CALLBACK}?`)).toBe(true);
    expect(parseDesktopCaptchaReturn(url!)).toEqual({ nonce, token });
  });

  test("rejects malformed or tampered captcha callbacks", () => {
    const nonce = "abcdef0123456789abcdef0123456789";
    expect(
      parseDesktopCaptchaReturn(
        `https://app.spellwake.com/auth/captcha?nonce=${nonce}&token=ok`,
      ),
    ).toBeNull();
    expect(
      parseDesktopCaptchaReturn(
        `${NATIVE_CAPTCHA_CALLBACK}?nonce=${nonce}&token=ok&extra=1`,
      ),
    ).toBeNull();
    expect(
      parseDesktopCaptchaReturn(
        `${NATIVE_CAPTCHA_CALLBACK}?nonce=${nonce}&token=ok#frag`,
      ),
    ).toBeNull();
    expect(
      parseDesktopCaptchaReturn(
        `${NATIVE_CAPTCHA_CALLBACK}?nonce=short&token=ok`,
      ),
    ).toBeNull();
    expect(
      parseDesktopCaptchaReturn(
        `${NATIVE_CAPTCHA_CALLBACK}?nonce=${nonce}&token=has%20space`,
      ),
    ).toBeNull();
    expect(
      parseDesktopCaptchaReturn(
        `${NATIVE_CAPTCHA_CALLBACK}?nonce=${nonce}&token=${"a".repeat(4097)}`,
      ),
    ).toBeNull();
    expect(desktopCaptchaReturnUrl("short", "ok")).toBeNull();
    expect(desktopCaptchaReturnUrl(nonce, "")).toBeNull();
  });
});
