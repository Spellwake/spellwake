import { describe, expect, test } from "bun:test";
import type { DeckDetail } from "@spellwake/application-contracts";
import {
  extractDeckRejectionMessage,
  inspectLobbyDecks,
  isCommanderFormat,
  lobbyDeckCompletenessIssue,
  resolveLobbyDeckIssue,
} from "./lobby-deck-readiness";

const DECK_ID = "11111111-1111-4111-8111-111111111111";
const REV_ID = "22222222-2222-4222-8222-222222222222";
const FORMAT_CMD_ID = "33333333-3333-4333-8333-333333333333";
const FORMAT_STD_ID = "44444444-4444-4444-8444-444444444444";
const DEF_A = "55555555-5555-4555-8555-555555555555";
const DEF_B = "66666666-6666-4666-8666-666666666666";
const DEF_C = "77777777-7777-4777-8777-777777777777";
const PRINT_A = "88888888-8888-4888-8888-888888888888";
const CUSTOM_A = "99999999-9999-4999-8999-999999999999";

function makeDeckDetail(overrides: {
  id?: string;
  revisionId?: string | null;
  formatKey?: string;
  formatName?: string;
  hasCustomCards?: boolean;
  entries?: NonNullable<DeckDetail["revision"]>["entries"];
  customEntries?: NonNullable<DeckDetail["revision"]>["customEntries"];
}): DeckDetail {
  const revisionId =
    overrides.revisionId === undefined ? REV_ID : overrides.revisionId;
  const formatKey = overrides.formatKey ?? "commander";
  const formatName =
    overrides.formatName ?? (formatKey === "commander" ? "Commander" : "Standard");
  return {
    deck: {
      id: overrides.id ?? DECK_ID,
      name: "Test Deck",
      mode: "open",
      currentRevisionId: revisionId,
      format: {
        id: formatKey === "commander" ? FORMAT_CMD_ID : FORMAT_STD_ID,
        key: formatKey,
        name: formatName,
      },
      appearance: {
        backId: DEF_A,
        sleeveId: null,
        diceId: DEF_B,
        playmatId: null,
      },
      hasCustomCards: overrides.hasCustomCards ?? false,
    },
    revision: revisionId
      ? {
          id: revisionId,
          number: "1",
          entries: overrides.entries ?? [],
          customEntries: overrides.customEntries ?? [],
        }
      : null,
  };
}

describe("lobbyDeckCompletenessIssue", () => {
  test("recognizes Commander by format key or display name", () => {
    expect(isCommanderFormat("commander", "Commander")).toBe(true);
    expect(isCommanderFormat("custom", "Commander")).toBe(true);
    expect(isCommanderFormat("standard", "Standard")).toBe(false);
  });

  test("accepts complete 100-card Commander decks with 1 or 2 commanders and resolved printings", () => {
    const soloCommander = makeDeckDetail({
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "99" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(soloCommander, {
        expectedRevisionId: REV_ID,
        allowCustomCards: false,
      }),
    ).toBeNull();

    const partnerCommanders = makeDeckDetail({
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_C, printingId: PRINT_A, section: "main", quantity: "98" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(partnerCommanders, {
        expectedRevisionId: REV_ID,
        allowCustomCards: false,
      }),
    ).toBeNull();
  });

  test("flags incomplete, oversized, or commanderless Commander decks", () => {
    const tooSmall = makeDeckDetail({
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "59" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(tooSmall, { allowCustomCards: false }),
    ).toBe("Choose a complete Commander deck.");

    const tooLarge = makeDeckDetail({
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "100" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(tooLarge, { allowCustomCards: false }),
    ).toBe("Choose a complete Commander deck.");

    const noCommander = makeDeckDetail({
      entries: [
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "100" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(noCommander, { allowCustomCards: false }),
    ).toBe("Choose a complete Commander deck.");

    const sideboardDoesNotCount = makeDeckDetail({
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "98" },
        { definitionId: DEF_C, printingId: PRINT_A, section: "sideboard", quantity: "1" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(sideboardDoesNotCount, { allowCustomCards: false }),
    ).toBe("Choose a complete Commander deck.");
  });

  test("flags unresolved printings in main/commander but ignores considering", () => {
    const missingPrinting = makeDeckDetail({
      entries: [
        { definitionId: DEF_A, printingId: null, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "99" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(missingPrinting, { allowCustomCards: false }),
    ).toBe("Save this deck again to resolve its card printings.");

    const consideringOnlyMissingPrinting = makeDeckDetail({
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "99" },
        { definitionId: DEF_C, printingId: null, section: "considering", quantity: "1" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(consideringOnlyMissingPrinting, {
        allowCustomCards: false,
      }),
    ).toBeNull();
  });

  test("enforces custom card policy and counts custom cards when allowed", () => {
    const withCustomCommander = makeDeckDetail({
      hasCustomCards: true,
      entries: [
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "99" },
      ],
      customEntries: [
        { customCardRevisionId: CUSTOM_A, section: "commander", quantity: "1" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(withCustomCommander, { allowCustomCards: false }),
    ).toBe("Choose a deck with supported cards.");
    expect(
      lobbyDeckCompletenessIssue(withCustomCommander, { allowCustomCards: true }),
    ).toBeNull();
  });

  test("validates 60-card minimum for non-Commander constructed decks", () => {
    const incompleteStandard = makeDeckDetail({
      formatKey: "standard",
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "main", quantity: "59" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "sideboard", quantity: "15" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(incompleteStandard, { allowCustomCards: false }),
    ).toBe("Choose a complete constructed deck.");

    const completeStandard = makeDeckDetail({
      formatKey: "standard",
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "main", quantity: "60" },
      ],
    });
    expect(
      lobbyDeckCompletenessIssue(completeStandard, { allowCustomCards: false }),
    ).toBeNull();
  });
});

describe("resolveLobbyDeckIssue & extractDeckRejectionMessage", () => {
  test("flags incomplete Commander deck even when local deckIssuesCache is cold", () => {
    expect(
      resolveLobbyDeckIssue({
        allowCustomCards: false,
        cachedIssues: null,
        inspectedIssue: "Choose a complete Commander deck.",
      }),
    ).toEqual({
      hasIssues: true,
      issueMessage: "Choose a complete Commander deck.",
    });
  });

  test("records server 409 deck rejection so the deck becomes disabled without trapping the player", () => {
    const rejection = extractDeckRejectionMessage({
      status: "fail",
      data: { deck: "Choose a complete Commander deck." },
    });
    expect(rejection).toBe("Choose a complete Commander deck.");
    expect(
      resolveLobbyDeckIssue({
        allowCustomCards: false,
        cachedIssues: [],
        inspectedIssue: null,
        rejectedIssue: rejection,
      }),
    ).toEqual({
      hasIssues: true,
      issueMessage: "Choose a complete Commander deck.",
    });

    expect(
      extractDeckRejectionMessage({
        status: "fail",
        data: { ready: "Waiting for players to be ready." },
      }),
    ).toBeNull();
  });
});

describe("inspectLobbyDecks", () => {
  test("short-circuits on first valid deck in JoinTableDialog mode and skips knownInvalid decks", async () => {
    const fetched: string[] = [];
    const incomplete = makeDeckDetail({
      id: "d1",
      revisionId: "r1",
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "40" },
      ],
    });
    const complete = makeDeckDetail({
      id: "d2",
      revisionId: "r2",
      entries: [
        { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
        { definitionId: DEF_B, printingId: PRINT_A, section: "main", quantity: "99" },
      ],
    });

    const result = await inspectLobbyDecks({
      candidates: [
        { id: "d0", revisionId: "r0", knownInvalid: true },
        { id: "d1", revisionId: "r1" },
        { id: "d2", revisionId: "r2" },
        { id: "d3", revisionId: "r3" },
      ],
      allowCustomCards: false,
      stopOnFirstValid: true,
      fetchDeck: async (c) => {
        fetched.push(c.id);
        return c.id === "d1" ? incomplete : complete;
      },
    });

    expect(fetched).toEqual(["d1", "d2"]);
    expect(result.hasValidDeck).toBe(true);
    expect(result.issuesByRevision).toEqual({
      r1: "Choose a complete Commander deck.",
    });
  });

  test("bounds concurrency in lobby mode and distinguishes complete vs incomplete Commander decks", async () => {
    let active = 0;
    let peak = 0;

    const candidates = Array.from({ length: 8 }, (_, idx) => ({
      id: `deck-${idx}`,
      revisionId: `rev-${idx}`,
    }));

    const result = await inspectLobbyDecks({
      candidates,
      allowCustomCards: false,
      stopOnFirstValid: false,
      concurrency: 3,
      fetchDeck: async (c) => {
        active += 1;
        peak = Math.max(peak, active);
        await Promise.resolve();
        active -= 1;
        const idx = Number(c.id.split("-")[1]);
        const isComplete = idx % 2 === 0;
        return makeDeckDetail({
          id: c.id,
          revisionId: c.revisionId,
          entries: [
            { definitionId: DEF_A, printingId: PRINT_A, section: "commander", quantity: "1" },
            {
              definitionId: DEF_B,
              printingId: PRINT_A,
              section: "main",
              quantity: isComplete ? "99" : "50",
            },
          ],
        });
      },
    });

    expect(peak).toBeLessThanOrEqual(3);
    expect(result.hasValidDeck).toBe(true);
    expect(Object.keys(result.issuesByRevision).sort()).toEqual([
      "rev-1",
      "rev-3",
      "rev-5",
      "rev-7",
    ]);
    expect(result.issuesByRevision["rev-1"]).toBe(
      "Choose a complete Commander deck.",
    );
  });
});
