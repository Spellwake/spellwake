import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  rememberedPlaytestReturn,
  rememberPlaytestReturn,
  sanitizePlaytestReturnPath,
} from "./playtest-return";

const card = "00000000-0000-4000-8000-000000000001";
const original = globalThis.localStorage;

describe("playtest return path", () => {
  beforeEach(() => {
    const entries = new Map<string, string>();
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: {
        getItem: (k: string) => entries.get(k) ?? null,
        setItem: (k: string, v: string) => void entries.set(k, v),
      },
    });
  });
  afterEach(() => {
    Object.defineProperty(globalThis, "localStorage", { configurable: true, value: original });
  });

  test("only custom card pages are valid destinations", () => {
    expect(sanitizePlaytestReturnPath(`/open-play/custom-cards/${card}`)).toBe(`/open-play/custom-cards/${card}`);
    expect(sanitizePlaytestReturnPath(`/open-play/custom-cards?card=${card}`)).toBe(`/open-play/custom-cards?card=${card}`);
    for (const bad of [null, "", "//evil.example", "/collection/decks", `/open-play/custom-cards/${card}/x`]) {
      expect(sanitizePlaytestReturnPath(bad)).toBeNull();
    }
  });

  test("a rejoined playtest remembers its card, and no other match borrows it", () => {
    rememberPlaytestReturn("match-1", `/open-play/custom-cards/${card}`);
    expect(rememberedPlaytestReturn("match-1")).toBe(`/open-play/custom-cards/${card}`);
    expect(rememberedPlaytestReturn("match-2")).toBeNull();
    expect(rememberedPlaytestReturn(null)).toBeNull();
  });

  test("a tampered destination is ignored", () => {
    rememberPlaytestReturn("match-1", "https://evil.example");
    expect(rememberedPlaytestReturn("match-1")).toBeNull();
  });
});
