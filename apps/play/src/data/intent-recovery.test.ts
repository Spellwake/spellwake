import { expect, test } from "bun:test";
import { createStore } from "jotai";
import {
  deckCommandDispositionSchema,
  deckCommandSchema,
  type AppearanceSelection,
  type DeckCommand,
} from "@spellwake/application-contracts";
import type { z } from "zod";
import type { deckCommandErrorsSchema } from "@spellwake/application-contracts";
import { createDeckJournalStore } from "./deck-journal";
import { recoverIntent } from "./intent-recovery";
import { appearanceForSettings } from "../decks/connected-mapping";

type DeckErrors = z.infer<typeof deckCommandErrorsSchema>;

const account = "7b0ab1bc-8bf0-4159-b951-4d15ca766c1d";
const deck = "8b0ab1bc-8bf0-4159-b951-4d15ca766c1d";
const origin = "https://api.example";

const fourSlotAppearance = {
  backId: "00000000-0000-4000-8000-000000000001",
  sleeveId: "00000000-0000-4000-8000-000000000002",
  diceId: "00000000-0000-4000-8000-000000000003",
  playmatId: null,
};

const baseSettings = {
  name: "Rock Printer — Thrasios & Toggo",
  mode: "open" as const,
  formatId: "468b8bae-253d-46f2-a041-ff96c03146f1",
  appearance: fourSlotAppearance,
};

function makeLockHarness() {
  const original = globalThis.navigator;
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: {
      locks: {
        request: async <T>(_name: string, fn: () => Promise<T>): Promise<T> =>
          fn(),
      },
    },
  });
  return () => {
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: original,
    });
  };
}

function makeStorage() {
  const values = new Map<string, string>();
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, value);
    },
    removeItem: (key: string) => {
      values.delete(key);
    },
  };
}

test("recoverIntent abandons a client-rejected command instead of bricking localStorage", async () => {
  const restore = makeLockHarness();
  try {
    const local = makeStorage();
    const atoms = createStore();
    const store = createDeckJournalStore(
      origin,
      account,
      { kind: "settings", deckId: deck },
      () => local,
    );

    const abandon = async () => {
      local.removeItem(store.key);
      atoms.set(store.actionAtom, { type: "refresh" });
    };

    const draft = {
      kind: "settings" as const,
      command: {
        deckId: deck,
        expected: baseSettings,
        settings: { ...baseSettings, name: "Rock Printer" },
      },
    };

    await expect(
      recoverIntent<typeof draft, DeckCommand, DeckErrors>(
        {
          type: "submit",
          expected: null,
          draft,
        },
        {
          key: store.key,
          build: (d) =>
            deckCommandSchema.parse({
              ...d,
              command: { ...d.command, requestId: crypto.randomUUID() },
            }),
          act: async (action) => atoms.set(store.actionAtom, action),
          abandon,
          send: async () => ({ status: "fail", data: { body: "invalid" } }),
          lookup: async () => ({ status: "fail", data: { body: "invalid" } }),
          refreshCurrent: async () => {},
        },
      ),
    ).rejects.toThrow("Couldn’t save right now. Try again.");

    expect(local.values.has(store.key)).toBe(false);
    expect(atoms.get(store.stateAtom)).toEqual({ status: "empty" });
  } finally {
    restore();
  }
});

test("recoverIntent with checkOnly abandons an unknown stale attempt without re-sending it", async () => {
  const restore = makeLockHarness();
  try {
    const local = makeStorage();
    const atoms = createStore();
    const store = createDeckJournalStore(
      origin,
      account,
      { kind: "settings", deckId: deck },
      () => local,
    );

    const staleCommand = deckCommandSchema.parse({
      kind: "settings",
      command: {
        requestId: crypto.randomUUID(),
        deckId: deck,
        expected: baseSettings,
        settings: { ...baseSettings, name: "Stale Name" },
      },
    });
    const unresolved = atoms.set(store.actionAtom, {
      type: "prepare",
      expected: null,
      command: staleCommand,
    })!;
    expect(unresolved.state).toBe("unresolved");

    let sendCalls = 0;
    const result = await recoverIntent<null, DeckCommand, DeckErrors>(
      {
        type: "recover",
        expected: unresolved,
        checkOnly: true,
      },
      {
        key: store.key,
        build: () => staleCommand,
        act: async (action) => atoms.set(store.actionAtom, action),
        abandon: async () => {
          local.removeItem(store.key);
          atoms.set(store.actionAtom, { type: "refresh" });
        },
        send: async () => {
          sendCalls += 1;
          return { status: "success", data: { resourceId: deck } };
        },
        lookup: async () => ({
          status: "success",
          data: deckCommandDispositionSchema.parse({
            state: "unknown",
            response: null,
          }),
        }),
        refreshCurrent: async () => {},
      },
    );

    expect(sendCalls).toBe(0);
    expect(result.state).toBe("unresolved");
    expect(local.values.has(store.key)).toBe(false);
    expect(atoms.get(store.stateAtom)).toEqual({ status: "empty" });
  } finally {
    restore();
  }
});

test("recoverIntent abandons an unknown failure when fallback error shape cannot be journaled", async () => {
  const restore = makeLockHarness();
  try {
    const local = makeStorage();
    const atoms = createStore();
    const store = createDeckJournalStore(
      origin,
      account,
      { kind: "settings", deckId: deck },
      () => local,
    );

    const draft = {
      kind: "settings" as const,
      command: {
        deckId: deck,
        expected: baseSettings,
        settings: { ...baseSettings, name: "Rock Printer" },
      },
    };

    await expect(
      recoverIntent<typeof draft, DeckCommand, DeckErrors>(
        {
          type: "submit",
          expected: null,
          draft,
        },
        {
          key: store.key,
          build: (d) =>
            deckCommandSchema.parse({
              ...d,
              command: { ...d.command, requestId: crypto.randomUUID() },
            }),
          act: async (action) => atoms.set(store.actionAtom, action),
          abandon: async () => {
            local.removeItem(store.key);
            atoms.set(store.actionAtom, { type: "refresh" });
          },
          send: async () => ({
            status: "error",
            message: "Service unavailable",
          }),
          lookup: async () => ({
            status: "success",
            data: deckCommandDispositionSchema.parse({
              state: "unknown",
              response: null,
            }),
          }),
          refreshCurrent: async () => {},
        },
      ),
    ).rejects.toThrow("Service unavailable");

    expect(local.values.has(store.key)).toBe(false);
    expect(atoms.get(store.stateAtom)).toEqual({ status: "empty" });
  } finally {
    restore();
  }
});

type TestAppearance = AppearanceSelection & { petId?: string | null };

test("appearanceForSettings preserves four-slot baseline and omits redundant petId: null", () => {
  const wickId = "e0000007-0001-4000-8000-000000000001";
  const otherSleeve = "00000000-0000-4000-8000-000000000099";
  const baseline: TestAppearance = fourSlotAppearance;

  // Renaming a deck without touching appearance keeps the 4-slot baseline verbatim.
  const renamed = appearanceForSettings<TestAppearance>(
    { ...baseline, petId: null },
    baseline,
  );
  expect(renamed).toEqual(baseline);
  expect("petId" in renamed).toBe(false);

  // Changing another slot on a petless deck still omits redundant petId: null.
  const sleeveChanged = appearanceForSettings<TestAppearance>(
    { ...baseline, sleeveId: otherSleeve, petId: null },
    baseline,
  );
  expect(sleeveChanged).toEqual({
    ...baseline,
    sleeveId: otherSleeve,
  });
  expect("petId" in sleeveChanged).toBe(false);

  // Equipping a pet sends petId, and removing an equipped pet sends explicit petId: null.
  const equipped = appearanceForSettings<TestAppearance>(
    { ...baseline, petId: wickId },
    baseline,
  );
  expect(equipped.petId).toBe(wickId);

  const removed = appearanceForSettings<TestAppearance>(
    { ...baseline, petId: null },
    { ...baseline, petId: wickId },
  );
  expect(removed.petId).toBeNull();
});
