import { describe, expect, test } from "bun:test";
import {
  emailProblem,
  isDisposableEmailDomain,
  normalizeEmail,
} from "./entry-flow";

describe("signup email guards", () => {
  test("normalizes plus aliases, googlemail, and Gmail dots", () => {
    expect(normalizeEmail("Alice.Smith+alt1@gmail.com")).toBe(
      "alicesmith@gmail.com",
    );
    expect(normalizeEmail("A.B+test@googlemail.com")).toBe("ab@gmail.com");
    expect(normalizeEmail("Player.One+mtg@proton.me")).toBe(
      "player.one@proton.me",
    );
  });

  test("blocks known disposable email domains and subdomains", () => {
    expect(isDisposableEmailDomain("bot@mailinator.com")).toBe(true);
    expect(isDisposableEmailDomain("bot@sub.yopmail.com")).toBe(true);
    expect(emailProblem("bot@guerrillamail.com")).toBe(
      "Please use a permanent email address.",
    );
  });

  test("allows standard emails and personal privacy relays", () => {
    expect(emailProblem("player@gmail.com")).toBeNull();
    expect(emailProblem("abc123@privaterelay.appleid.com")).toBeNull();
  });
});
