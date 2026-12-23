import { describe, expect, test } from "bun:test";
import { z } from "zod";
import artifact from "../fixtures/player-wire.json";
import {
  nativeRevisionSchema,
  playerBasisSchema,
  playerHandleSchema,
  rulesCountSchema,
  rulesIntegerSchema,
  playerCommandSchema,
  playerActionSchema,
  playerManaSpendPolicySchema,
  canPayManaPip,
  satisfiesManaSpend,
  assignRequiredManaSpend,
  playerChoiceSchema,
  playerDecisionSchema,
  playerDecisionReferences,
  playerPromptDomainSchema,
  playerPromptCategorySchema,
  playerPromptReplySchema,
  playerCastFaceSchema,
  playerZoneKindSchema,
  playerChoicePageSchema,
  playerChoiceQuerySchema,
  validPlayerDecision,
  validPlayerChoice,
  validPlayerChoicePage,
  playerSnapshotSchema,
  playerAbilityKindSchema,
  playerEnglishLabelSchema,
  validPlayerSnapshot,
  playerReceiptSchema,
  playerReceiptQuerySchema,
  validPlayerReceipt,
  validPlayerReceipts,
  playerCursorSchema,
  validPlayerCursor,
  playerReconnectRequestSchema,
  validPlayerReconnectRequest,
  playerReconnectSchema,
  validPlayerReconnect,
  playerVisibleEventSchema,
  playerTerminalSchema,
  validPlayerVisibleEvent,
  playerHistoryQuerySchema,
  playerHistoryPageSchema,
  validPlayerHistoryQuery,
  validPlayerHistoryPage,
  playerPresentationSchema,
  playerStreamFrameSchema,
  playerStreamRequestSchema,
  validPlayerStreamRequest,
  validPlayerStreamFrame,
  playerReplayCodecSchema,
  playerReplayModeSchema,
  playerReplayRequestSchema,
  playerReplayFrameSchema,
  validPlayerReplayRequest,
  validPlayerReplayFrame,
} from "./player.ts";
import { amountSchema, identifierSchema } from "./primitives.ts";
import { playerPublicPropertiesSchema } from "./player-views.ts";
import { parseStrictJson } from "./raw-json.ts";
const baseContext = z.strictObject({
  basis: playerBasisSchema,
  viewer: identifierSchema,
  roster: z.array(identifierSchema),
  descriptor: playerDecisionSchema.optional(),
  query: playerChoiceQuerySchema.optional(),
  pages: z.array(playerChoicePageSchema).default([]),
  authorizedFullDisclosure: z.boolean().default(false),
  throughSequence: amountSchema.optional(),
  visibleObjects: z.array(playerHandleSchema).default([]),
  knownIdentities: z.array(playerHandleSchema).default([]),
  orderedZones: z.array(playerHandleSchema).default([]),
  creatureTypeMembers: z.array(playerEnglishLabelSchema).default([]),
  abilityBindings: z
    .array(
      z.strictObject({
        source: playerHandleSchema,
        handle: playerHandleSchema,
        kind: playerAbilityKindSchema,
      }),
    )
    .default([]),
  original: playerCommandSchema.optional(),
  receiptQuery: playerReceiptQuerySchema.optional(),
  reconnectRequest: playerReconnectRequestSchema.optional(),
  issuedCursor: playerCursorSchema.nullable().optional(),
  snapshotCursor: playerCursorSchema.optional(),
  historyQuery: playerHistoryQuerySchema.optional(),
  scannedCursor: playerCursorSchema.optional(),
  hasMore: z.boolean().default(false),
  previousCursor: playerCursorSchema.nullable().optional(),
  presentation: playerPresentationSchema.optional(),
  streamGap: z.boolean().default(false),
  expectedEffect: z
    .enum(["apply-snapshot", "refresh-presentation", "require-snapshot"])
    .optional(),
  replayRequest: playerReplayRequestSchema.optional(),
  replayAuth: z
    .strictObject({
      requesterAccountId: identifierSchema,
      participantAccountIds: z.array(identifierSchema),
      historicalSeatId: identifierSchema,
      historicalSeatOwner: identifierSchema.nullable(),
      completed: z.boolean(),
      fullInformationEligible: z.boolean(),
      sourceGameId: identifierSchema,
      sourceContextId: identifierSchema,
      releaseId: identifierSchema,
      schemaRevision: playerReplayCodecSchema,
    })
    .optional(),
});
const eventFactsSchema = z.strictObject({
  before: playerSnapshotSchema,
  after: playerSnapshotSchema,
  beforeContext: baseContext,
  afterContext: baseContext,
  terminal: playerTerminalSchema.nullable(),
});
const context = baseContext.extend({
  eventFacts: eventFactsSchema.optional(),
  historyEvents: z.array(eventFactsSchema).default([]),
});
function eventFacts(f: z.infer<typeof eventFactsSchema>) {
  const beforeSequence = f.beforeContext.throughSequence;
  const afterSequence = f.afterContext.throughSequence;
  if (beforeSequence === undefined || afterSequence === undefined)
    throw new Error("missing historical fixture frontier");
  return {
    before: f.before,
    after: f.after,
    beforeProjection: { ...f.beforeContext, throughSequence: beforeSequence },
    afterProjection: { ...f.afterContext, throughSequence: afterSequence },
    terminal: f.terminal,
  };
}
test("a face owns its X and a single divided clause can coexist with other target groups", () => {
  const fixture = artifact.cases.find(item => item.name === "view-partial-mixed-disclosure")!;
  const facts = context.parse("context" in fixture ? fixture.context : undefined);
  const raw = parseStrictJson(fixture.wire);
  if (!raw.success || !facts.throughSequence) throw Error("missing snapshot fixture");
  const snapshot = playerSnapshotSchema.parse(raw.value);
  const valid = (offer: object) => validPlayerSnapshot(
    playerSnapshotSchema.parse({ ...snapshot, castOffers: [{ source: "o-hand", ...offer }] }),
    { ...facts, throughSequence: facts.throughSequence! },
  );
  const right = { id: "right", label: "Right", face: "split-right", x: 2 };
  expect(valid({ costOptions: [right] })).toBe(true);
  expect(valid({ costOptions: [{ ...right, face: undefined }] })).toBe(false);
  const targets = [{ kind: "object", handle: "o-face" }];
  const split = { ask: "Divide", group: 0, targets, division: { maximum: 1, total: 4 } };
  const fixed = { ask: "Choose", group: 1, targets };
  expect(valid({ useSlotTargets: true, slots: [split, fixed] })).toBe(true);
  expect(valid({ useSlotTargets: true, slots: [fixed, split] })).toBe(true);
  expect(valid({ slots: [split, fixed] })).toBe(false);
  expect(valid({ useSlotTargets: true, slots: [split, { ...split, group: 1 }] })).toBe(false);
  expect(valid({ useSlotTargets: true, slots: [split, { ...fixed, group: 0 }] })).toBe(false);
});

test("only completed disclosure can carry a whole six-deck handle rotation", () => {
  const fixture = artifact.cases.find(x => x.name === "replay-full-historical-observation")!;
  const frame = playerReplayFrameSchema.parse(JSON.parse(fixture.wire));
  const event = frame.history.events[0]!;
  const change = event.changes[0]!;
  // This tests the wire envelope. Context validation still checks each change.
  event.changes = Array(1200).fill(change);
  expect(playerReplayFrameSchema.safeParse(frame).success).toBe(true);
  expect(playerHistoryPageSchema.safeParse(frame.history).success).toBe(false);
  expect(playerVisibleEventSchema.safeParse(event).success).toBe(false);
  frame.request.mode = "historical-seat";
  expect(playerReplayFrameSchema.safeParse(frame).success).toBe(false);
  frame.request.mode = "completed-full-information";
  event.changes = Array(2041).fill(change);
  expect(playerReplayFrameSchema.safeParse(frame).success).toBe(false);
});

describe("shared original player wire", () => {
  for (const fixture of artifact.cases) {
    test(fixture.name, () => {
      const raw = parseStrictJson(fixture.wire);
      let valid = false;
      if (raw.success) {
        const ctx = context.safeParse(
          "context" in fixture ? fixture.context : undefined,
        );
        switch (fixture.kind) {
          case "replay_schema":
            valid = playerReplayCodecSchema.safeParse(raw.value).success;
            break;
          case "replay_mode":
            valid = playerReplayModeSchema.safeParse(raw.value).success;
            break;
          case "replay_request": {
            const p = playerReplayRequestSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              validPlayerReplayRequest(p.data, ctx.data.issuedCursor ?? null);
            break;
          }
          case "replay_frame": {
            const p = playerReplayFrameSchema.safeParse(raw.value);
            if (
              p.success &&
              ctx.success &&
              ctx.data.replayAuth !== undefined &&
              ctx.data.replayRequest !== undefined &&
              ctx.data.scannedCursor !== undefined &&
              ctx.data.throughSequence !== undefined
            ) {
              const c = ctx.data;
              const a = ctx.data.replayAuth;
              valid = validPlayerReplayFrame(p.data, ctx.data.replayRequest, {
                requesterAccountId: a.requesterAccountId,
                participantAccountIds: a.participantAccountIds,
                historicalSeatId: a.historicalSeatId,
                historicalSeatOwner: a.historicalSeatOwner,
                completed: a.completed,
                fullInformationEligible: a.fullInformationEligible,
                source: {
                  gameId: a.sourceGameId,
                  contextId: a.sourceContextId,
                  releaseId: a.releaseId,
                  schemaRevision: a.schemaRevision,
                },
                projection: { ...c, throughSequence: ctx.data.throughSequence },
                history: {
                  viewer: c.viewer,
                  requestedCursor: c.issuedCursor ?? null,
                  scannedCursor: ctx.data.scannedCursor,
                  hasMore: c.hasMore,
                  events: c.historyEvents.map(eventFacts),
                },
              });
            }
            break;
          }
          case "rules_integer":
            valid = rulesIntegerSchema.safeParse(raw.value).success;
            break;
          case "rules_count":
            valid = rulesCountSchema.safeParse(raw.value).success;
            break;
          case "native_revision":
            valid = nativeRevisionSchema.safeParse(raw.value).success;
            break;
          case "handle":
            valid = playerHandleSchema.safeParse(raw.value).success;
            break;
          case "basis":
            valid = playerBasisSchema.safeParse(raw.value).success;
            break;
          case "command":
            valid = playerCommandSchema.safeParse(raw.value).success;
            break;
          case "decision": {
            const p = playerDecisionSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              validPlayerDecision(
                p.data,
                ctx.data.basis,
                ctx.data.viewer,
                ctx.data.roster,
                ctx.data.authorizedFullDisclosure,
              );
            break;
          }
          case "choice": {
            const p = playerCommandSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.descriptor !== undefined &&
              validPlayerChoice(
                ctx.data.descriptor,
                p.data,
                ctx.data.viewer,
                ctx.data.roster,
                ctx.data.pages,
              );
            if (valid && p.success) expect(p.data).toEqual(raw.value);
            break;
          }
          case "choice_query":
            valid = playerChoiceQuerySchema.safeParse(raw.value).success;
            break;
          case "choice_page": {
            const p = playerChoicePageSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.query !== undefined &&
              validPlayerChoicePage(p.data, ctx.data.query, ctx.data.viewer);
            break;
          }
          case "snapshot": {
            const p = playerSnapshotSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.throughSequence !== undefined &&
              validPlayerSnapshot(p.data, {
                ...ctx.data,
                throughSequence: ctx.data.throughSequence,
              });
            break;
          }
          case "receipt": {
            const p = playerReceiptSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.original !== undefined &&
              validPlayerReceipt(p.data, ctx.data.original, ctx.data.viewer);
            break;
          }
          case "event": {
            const p = playerVisibleEventSchema.safeParse(raw.value);
            if (p.success && ctx.success && ctx.data.eventFacts !== undefined) {
              valid = validPlayerVisibleEvent(
                p.data,
                eventFacts(ctx.data.eventFacts),
              );
            }
            break;
          }
          case "receipt_query":
            valid = playerReceiptQuerySchema.safeParse(raw.value).success;
            break;
          case "history_query": {
            const p = playerHistoryQuerySchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              validPlayerHistoryQuery(
                p.data,
                ctx.data.viewer,
                ctx.data.issuedCursor ?? null,
              );
            break;
          }
          case "stream": {
            const p = playerStreamFrameSchema.safeParse(raw.value);
            if (
              p.success &&
              ctx.success &&
              ctx.data.throughSequence !== undefined
            ) {
              const c = ctx.data;
              const facts =
                c.streamGap &&
                c.issuedCursor !== undefined &&
                c.issuedCursor !== null
                  ? { kind: "gap" as const, requestedCursor: c.issuedCursor }
                  : c.presentation !== undefined &&
                      c.snapshotCursor !== undefined
                    ? {
                        kind: "snapshot" as const,
                        projection: {
                          ...c,
                          throughSequence: ctx.data.throughSequence,
                        },
                        issuedCursor: c.snapshotCursor,
                        presentation: c.presentation,
                      }
                    : null;
              if (facts !== null) {
                const effect = validPlayerStreamFrame(
                  p.data,
                  c.previousCursor ?? null,
                  facts,
                );
                valid = effect !== null;
                if (effect !== null) expect(effect).toBe(c.expectedEffect);
              }
            }
            break;
          }
          case "history_page": {
            const p = playerHistoryPageSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.historyQuery !== undefined &&
              ctx.data.scannedCursor !== undefined &&
              validPlayerHistoryPage(p.data, ctx.data.historyQuery, {
                viewer: ctx.data.viewer,
                requestedCursor: ctx.data.issuedCursor ?? null,
                scannedCursor: ctx.data.scannedCursor,
                hasMore: ctx.data.hasMore,
                events: ctx.data.historyEvents.map(eventFacts),
              });
            break;
          }
          case "cursor": {
            const p = playerCursorSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.issuedCursor !== undefined &&
              ctx.data.issuedCursor !== null &&
              validPlayerCursor(p.data, ctx.data.issuedCursor, ctx.data.viewer);
            break;
          }
          case "stream_request": {
            const p = playerStreamRequestSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              validPlayerStreamRequest(
                p.data,
                ctx.data.viewer,
                ctx.data.issuedCursor ?? null,
              );
            break;
          }
          case "reconnect_request": {
            const p = playerReconnectRequestSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              validPlayerReconnectRequest(
                p.data,
                ctx.data.viewer,
                ctx.data.issuedCursor ?? null,
              );
            break;
          }
          case "reconnect": {
            const p = playerReconnectSchema.safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.reconnectRequest !== undefined &&
              ctx.data.snapshotCursor !== undefined &&
              ctx.data.throughSequence !== undefined &&
              validPlayerReconnect(p.data, ctx.data.reconnectRequest, {
                projection: {
                  ...ctx.data,
                  throughSequence: ctx.data.throughSequence,
                },
                requestedCursor: ctx.data.issuedCursor ?? null,
                snapshotCursor: ctx.data.snapshotCursor,
              });
            break;
          }
          case "receipt_results": {
            const p = z
              .strictObject({ receipts: z.array(playerReceiptSchema) })
              .safeParse(raw.value);
            valid =
              p.success &&
              ctx.success &&
              ctx.data.receiptQuery !== undefined &&
              validPlayerReceipts(
                ctx.data.receiptQuery,
                p.data.receipts,
                ctx.data.viewer,
              );
            break;
          }
          default:
            throw new Error("Unknown maintained player fixture kind");
        }
      }
      expect(valid).toBe(fixture.valid);
    });
  }
});

test("shared planar objects have displayable types", () => {
  const types = playerPublicPropertiesSchema.shape.cardTypes;
  expect(types.parse(["plane"])).toEqual(["plane"]);
  expect(types.parse(["scheme"])).toEqual(["scheme"]);
  expect(types.parse(["phenomenon"])).toEqual(["phenomenon"]);
  expect(types.safeParse(["plane", "plane"]).success).toBe(false);
});

test("current keyword properties admit combined abilities and reject duplicates or unknown labels", () => {
  const keywords = playerPublicPropertiesSchema.shape.keywords;
  expect(
    keywords.safeParse(["flying", "double-strike", "lifelink"]).success,
  ).toBe(true);
  expect(keywords.safeParse(["flying", "flying"]).success).toBe(false);
  expect(keywords.safeParse(["unknown-keyword"]).success).toBe(false);
});

test("a classification prompt names an actual participant independently of the chooser", () => {
  const viewer = "00000000-0000-4000-8000-000000000001";
  const opponent = "00000000-0000-4000-8000-000000000002";
  const offer = playerDecisionSchema.parse({
    basis: { gameId: viewer, contextId: opponent, epoch: "0", revision: "4" },
    decision: "classify",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "prompt-choice",
    deadlineAt: null,
    domain: {
      kind: "prompt-choice",
      category: "generic",
      prompt: {
        kind: "options",
        perPlayerSeatId: opponent,
        minimum: 1,
        maximum: 1,
        allowRepeat: false,
        options: [{ handle: "friend", label: "Friend" }, { handle: "foe", label: "Foe" }],
      },
    },
  });
  expect(playerDecisionReferences(offer, new Set(), new Set(), [viewer, opponent])).toBe(true);
  expect(playerDecisionReferences(offer, new Set(), new Set(), [viewer])).toBe(false);
});

test("choosing a revealed pile preserves membership, empty piles and one-based replies", () => {
  const viewer = "00000000-0000-4000-8000-000000000001";
  const opponent = "00000000-0000-4000-8000-000000000002";
  const roster = [viewer, opponent];
  const basis = { gameId: viewer, contextId: opponent, epoch: "0", revision: "4" };
  const input = {
    basis,
    decision: "take",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "number",
    deadlineAt: null,
    domain: { kind: "number", minimum: "1", maximum: "2", piles: [["a", "b"], []] },
  };
  const offer = playerDecisionSchema.parse(input);
  expect(validPlayerDecision(offer, basis, viewer, roster)).toBe(true);
  expect(validPlayerDecision(offer, basis, opponent, roster)).toBe(false);
  expect(playerDecisionReferences(offer, new Set(["a", "b"]), new Set(), roster)).toBe(true);
  expect(playerDecisionReferences(offer, new Set(["a"]), new Set(), roster)).toBe(false);
  for (const change of [{ piles: [["a"], ["a"]] }, { piles: [["a"]] }, { maximum: "3" }]) {
    expect(playerDecisionSchema.safeParse({
      ...input, domain: { ...input.domain, ...change },
    }).success).toBe(false);
  }
  for (const value of ["0", "1", "2", "3"]) {
    const command = playerCommandSchema.parse({
      requestId: viewer, basis,
      action: { kind: "choose", decision: "take", response: { kind: "number", value } },
    });
    expect(validPlayerChoice(offer, command, viewer, roster)).toBe(value === "1" || value === "2");
  }
});

test("library search permits one offered card or a failed find, privately", () => {
  const [viewer, opponent] = [
    "00000000-0000-4000-8000-000000000001",
    "00000000-0000-4000-8000-000000000002",
  ];
  const roster = [viewer!, opponent!];
  const basis = {
    gameId: viewer!,
    contextId: opponent!,
    epoch: "0",
    revision: "4",
  };
  const offer = playerDecisionSchema.parse({
    basis,
    decision: "search",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "library-search",
    deadlineAt: null,
    domain: {
      kind: "library-search",
      inspected: ["Island", "Swamp", "Library creature"],
      eligible: [{ handle: "island", label: "Island" }],
      castOffers: [{ source: "creature", label: "Library creature",
        payment: { spend: [{ color: "green", amount: "7" }] } }],
    },
  });
  expect(validPlayerDecision(offer, basis, viewer!, roster)).toBe(true);
  expect(validPlayerDecision(offer, basis, opponent!, roster)).toBe(false);
  expect(
    validPlayerDecision(
      { ...offer, visibility: "public" },
      basis,
      opponent!,
      roster,
    ),
  ).toBe(false);
  for (const [objects, expected] of [
    [[], true],
    [["island"], true],
    [["swamp"], false],
    [["creature"], false],
  ] as const) {
    const command = playerCommandSchema.parse({
      requestId: viewer,
      basis,
      action: {
        kind: "choose",
        decision: "search",
        response: { kind: "objects", objects },
      },
    });
    expect(validPlayerChoice(offer, command, viewer!, roster)).toBe(expected);
  }
  for (const kind of ["cycle", "transmute"]) {
    const body = {
      requestId: viewer,
      basis,
      action: { kind, source: "hand", ability: "ability", payment: null },
    };
    expect(playerCommandSchema.safeParse(body).success).toBe(true);
    expect(
      playerCommandSchema.safeParse({
        ...body,
        action: { ...body.action, target: "invented" },
      }).success,
    ).toBe(false);
  }
});

test("prompt distribute, battlefield-or-hand search, trigger-modes allowRepeat, and madness-cast allowsX match Rust wire", () => {
  const [viewer, opponent] = [
    "00000000-0000-4000-8000-000000000001",
    "00000000-0000-4000-8000-000000000002",
  ];
  const roster = [viewer!, opponent!];
  const basis = {
    gameId: viewer!,
    contextId: opponent!,
    epoch: "0",
    revision: "5",
  };

  // 1. PlayerPromptDomain::Distribute + PlayerPromptReply::Distribution
  const distributeDomain = playerPromptDomainSchema.parse({
    kind: "distribute",
    candidates: ["target-a", "target-b"],
    total: 3,
  });
  expect(distributeDomain.kind).toBe("distribute");
  const validReply = playerPromptReplySchema.parse({
    kind: "distribution",
    allocations: [
      ["target-a", 2],
      ["target-b", 1],
    ],
  });
  expect(validReply.kind).toBe("distribution");
  expect(
    playerPromptReplySchema.safeParse({
      kind: "distribution",
      allocations: [
        ["target-a", 2],
        ["target-a", 1],
      ],
    }).success,
  ).toBe(false);

  const distributeOffer = playerDecisionSchema.parse({
    basis,
    decision: "prompt-dist",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "prompt-choice",
    deadlineAt: null,
    domain: {
      kind: "prompt-choice",
      category: "generic",
      prompt: distributeDomain,
    },
  });
  expect(validPlayerDecision(distributeOffer, basis, viewer!, roster)).toBe(true);
  expect(
    playerDecisionReferences(
      distributeOffer,
      new Set(["target-a", "target-b"]),
      new Set(),
      roster,
    ),
  ).toBe(true);
  expect(
    playerDecisionReferences(
      distributeOffer,
      new Set(["target-a"]),
      new Set(),
      roster,
    ),
  ).toBe(false);
  const makeDistCmd = (allocations: [string, number][]) =>
    playerCommandSchema.parse({
      requestId: viewer,
      basis,
      action: {
        kind: "choose",
        decision: "prompt-dist",
        response: {
          kind: "prompt-choice",
          reply: { kind: "distribution", allocations },
        },
      },
    });
  expect(
    validPlayerChoice(
      distributeOffer,
      makeDistCmd([
        ["target-a", 2],
        ["target-b", 1],
      ]),
      viewer!,
      roster,
    ),
  ).toBe(true);
  expect(
    validPlayerChoice(
      distributeOffer,
      makeDistCmd([["target-a", 2]]),
      viewer!,
      roster,
    ),
  ).toBe(false);
  expect(
    validPlayerChoice(
      distributeOffer,
      makeDistCmd([["unknown", 3]]),
      viewer!,
      roster,
    ),
  ).toBe(false);

  // 2. PlayerSearchMode::BattlefieldOrHand ("battlefield-or-hand") + SearchToDestination
  const searchOffer = playerDecisionSchema.parse({
    basis,
    decision: "search-dest",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "library-search",
    deadlineAt: null,
    domain: {
      kind: "library-search",
      mode: "battlefield-or-hand",
      inspected: ["Forest"],
      eligible: [{ handle: "forest-1", label: "Forest" }],
    },
  });
  expect(validPlayerDecision(searchOffer, basis, viewer!, roster)).toBe(true);
  expect(
    validPlayerChoice(
      searchOffer,
      playerCommandSchema.parse({
        requestId: viewer,
        basis,
        action: {
          kind: "choose",
          decision: "search-dest",
          response: {
            kind: "search-to-destination",
            object: "forest-1",
            battlefield: true,
          },
        },
      }),
      viewer!,
      roster,
    ),
  ).toBe(true);
  expect(
    validPlayerChoice(
      searchOffer,
      playerCommandSchema.parse({
        requestId: viewer,
        basis,
        action: {
          kind: "choose",
          decision: "search-dest",
          response: {
            kind: "search-to-destination",
            object: null,
            battlefield: false,
          },
        },
      }),
      viewer!,
      roster,
    ),
  ).toBe(true);
  expect(
    playerCommandSchema.safeParse({
      requestId: viewer,
      basis,
      action: {
        kind: "choose",
        decision: "search-dest",
        response: {
          kind: "search-to-destination",
          object: null,
          battlefield: true,
        },
      },
    }).success,
  ).toBe(false);
  expect(
    validPlayerChoice(
      searchOffer,
      playerCommandSchema.parse({
        requestId: viewer,
        basis,
        action: {
          kind: "choose",
          decision: "search-dest",
          response: { kind: "objects", objects: ["forest-1"] },
        },
      }),
      viewer!,
      roster,
    ),
  ).toBe(false);

  // 3. TriggerModes.allowRepeat and MadnessCast.allowsX
  const triggerModesOffer = playerDecisionSchema.parse({
    basis,
    decision: "trigger-modes-1",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "modes",
    deadlineAt: null,
    domain: {
      kind: "trigger-modes",
      minimum: 1,
      maximum: 2,
      distinctTargets: false,
      allowRepeat: true,
      modes: [
        { index: 0, targetRequired: false, targets: [] },
        { index: 1, targetRequired: false, targets: [] },
      ],
    },
  });
  expect(validPlayerDecision(triggerModesOffer, basis, viewer!, roster)).toBe(true);
  const repeatCommand = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: {
      kind: "choose",
      decision: triggerModesOffer.decision,
      response: {
        kind: "trigger-modes",
        modes: [{ mode: 0, target: null }, { mode: 0, target: null }],
      },
    },
  });
  const offer = (allowRepeat: boolean, indices: number[]) =>
    playerDecisionSchema.safeParse({
      ...triggerModesOffer,
      domain: {
        ...triggerModesOffer.domain,
        allowRepeat,
        modes: indices.map((index) => ({ index, targetRequired: false, targets: [] })),
      },
    });
  const repeated = offer(true, [0]);
  const unique = offer(false, [0, 1]);
  expect(repeated.success && validPlayerChoice(repeated.data, repeatCommand, viewer!, roster)).toBe(true);
  expect(unique.success).toBe(true);
  expect(unique.success && validPlayerChoice(unique.data, repeatCommand, viewer!, roster)).toBe(false);
  expect(offer(false, [0]).success).toBe(false);
  expect(offer(true, []).success).toBe(false);
  expect(offer(true, [0, 0]).success).toBe(false);

  const madnessOffer = playerDecisionSchema.parse({
    basis,
    decision: "madness-1",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "optional-effect",
    deadlineAt: null,
    domain: {
      kind: "madness-cast",
      allowsX: true,
      spell: "spell-1",
      generic: "0",
      required: [],
      targetRequired: false,
      targets: [],
    },
  });
  expect(validPlayerDecision(madnessOffer, basis, viewer!, roster)).toBe(true);
  const madnessWithX = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: {
      kind: "choose",
      decision: "madness-1",
      response: {
        kind: "madness-cast",
        chosenX: "3",
        target: null,
        payment: null,
      },
    },
  });
  expect(validPlayerChoice(madnessOffer, madnessWithX, viewer!, roster)).toBe(true);
  const madnessNoXOffer = playerDecisionSchema.parse({
    ...madnessOffer,
    domain: {
      kind: "madness-cast",
      spell: "spell-1",
      generic: "0",
      required: [],
      targetRequired: false,
      targets: [],
    },
  });
  expect(validPlayerChoice(madnessNoXOffer, madnessWithX, viewer!, roster)).toBe(false);
});

test("wire parity covers discard-special-action, prompt text/artist/categories, split-extra, and ante/absolutely-removed zones", () => {
  const viewer = "11111111-1111-4111-8111-111111111111";
  const opponent = "22222222-2222-4222-8222-222222222222";
  const roster = [viewer, opponent];
  const basis = {
    gameId: viewer,
    contextId: opponent,
    epoch: "0",
    revision: "7",
  };

  const roll = { requestId: viewer, basis, action: { kind: "roll-planar-die" } };
  expect(playerCommandSchema.parse(roll).action).toEqual(roll.action);
  expect(playerCommandSchema.safeParse({
    ...roll, action: { ...roll.action, outcome: "chaos" },
  }).success).toBe(false);

  // 1. DiscardSpecialAction
  const discardSpecial = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: {
      kind: "discard-special-action",
      source: "vultures-hand-1",
    },
  });
  expect(discardSpecial.action.kind).toBe("discard-special-action");

  // 2. PlayerPromptCategory::{TabletopHonorSystem, Subgame, PhysicalFlip}
  for (const category of [
    "tabletop-honor-system",
    "subgame",
    "physical-flip",
  ] as const) {
    expect(playerPromptCategorySchema.parse(category)).toBe(category);
  }

  // 3. PlayerPromptDomain::{Text, Artist, ArtistExcluding} + PlayerPromptReply::Text
  const textDomain = playerPromptDomainSchema.parse({
    kind: "text",
    prompt: "Name a favorite flavor word",
  });
  const artistDomain = playerPromptDomainSchema.parse({ kind: "artist" });
  const artistExclDomain = playerPromptDomainSchema.parse({
    kind: "artist-excluding",
    excluded: "Mark Tedin",
  });
  expect(
    playerPromptDomainSchema.safeParse({ kind: "text", prompt: "" }).success,
  ).toBe(false);
  expect(
    playerPromptDomainSchema.safeParse({
      kind: "artist-excluding",
      excluded: "   ",
    }).success,
  ).toBe(false);
  expect(
    playerPromptReplySchema.safeParse({ kind: "text", value: "   " }).success,
  ).toBe(false);
  expect(
    playerPromptReplySchema.safeParse({ kind: "text", value: "bad\0null" })
      .success,
  ).toBe(false);

  const makePromptOffer = (
    decision: string,
    category: "tabletop-honor-system" | "subgame" | "physical-flip",
    prompt: z.infer<typeof playerPromptDomainSchema>,
  ) =>
    playerDecisionSchema.parse({
      basis,
      decision,
      respondingSeatIds: [viewer],
      visibility: "public",
      kind: "prompt-choice",
      deadlineAt: null,
      domain: { kind: "prompt-choice", category, prompt },
    });

  const textOffer = makePromptOffer(
    "prompt-text",
    "tabletop-honor-system",
    textDomain,
  );
  const artistOffer = makePromptOffer("prompt-artist", "subgame", artistDomain);
  const artistExclOffer = makePromptOffer(
    "prompt-artist-excl",
    "physical-flip",
    artistExclDomain,
  );
  for (const offer of [textOffer, artistOffer, artistExclOffer]) {
    expect(validPlayerDecision(offer, basis, viewer, roster)).toBe(true);
    expect(
      playerDecisionReferences(offer, new Set(), new Set(), roster),
    ).toBe(true);
  }

  const makeTextReply = (decision: string, value: string) =>
    playerCommandSchema.parse({
      requestId: viewer,
      basis,
      action: {
        kind: "choose",
        decision,
        response: {
          kind: "prompt-choice",
          reply: { kind: "text", value },
        },
      },
    });
  expect(
    validPlayerChoice(
      textOffer,
      makeTextReply("prompt-text", "Sparkling"),
      viewer,
      roster,
    ),
  ).toBe(true);
  expect(
    validPlayerChoice(
      artistOffer,
      makeTextReply("prompt-artist", "Rebecca Guay"),
      viewer,
      roster,
    ),
  ).toBe(true);
  expect(
    validPlayerChoice(
      artistExclOffer,
      makeTextReply("prompt-artist-excl", "Rebecca Guay"),
      viewer,
      roster,
    ),
  ).toBe(true);
  expect(
    validPlayerChoice(
      artistExclOffer,
      makeTextReply("prompt-artist-excl", "mark tedin"),
      viewer,
      roster,
    ),
  ).toBe(false);

  // 4. PlayerCastFace::SplitExtra { index }
  expect(playerCastFaceSchema.parse({ "split-extra": { index: 0 } })).toEqual({
    "split-extra": { index: 0 },
  });
  expect(
    playerCastFaceSchema.safeParse({ "split-extra": { index: 256 } }).success,
  ).toBe(false);
  const splitExtraCast = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: {
      kind: "cast-with-resources",
      face: { "split-extra": { index: 2 } },
      source: "five-way-split",
      target: null,
      payment: null,
      resources: [],
    },
  });
  expect(splitExtraCast.action.kind).toBe("cast-with-resources");

  // 5. PlayerZoneKind::{OutsideTheGame, Ante, AbsolutelyRemoved}
  for (const zoneKind of [
    "outside-the-game",
    "ante",
    "absolutely-removed",
  ] as const) {
    expect(playerZoneKindSchema.parse(zoneKind)).toBe(zoneKind);
  }

  const snapshot = playerSnapshotSchema.parse({
    basis,
    viewerSeatId: viewer,
    throughEventSequence: "1",
    players: [
      {
        seatId: viewer,
        life: "20",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "0",
        libraryCount: "0",
        eliminated: false,
      },
      {
        seatId: opponent,
        life: "20",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "0",
        libraryCount: "0",
        eliminated: false,
      },
    ],
    zones: [
      { handle: "z-lib-a", zoneType: "library", ownerSeatId: viewer, visibility: "hidden", hiddenCount: "0" },
      { handle: "z-hand-a", zoneType: "hand", ownerSeatId: viewer, visibility: "visible", objects: [], orderKnown: false },
      { handle: "z-gy-a", zoneType: "graveyard", ownerSeatId: viewer, visibility: "visible", objects: [], orderKnown: true },
      { handle: "z-sb-a", zoneType: "outside-the-game", ownerSeatId: viewer, visibility: "visible", objects: [], orderKnown: false },
      { handle: "z-lib-b", zoneType: "library", ownerSeatId: opponent, visibility: "hidden", hiddenCount: "0" },
      { handle: "z-hand-b", zoneType: "hand", ownerSeatId: opponent, visibility: "hidden", hiddenCount: "0" },
      { handle: "z-gy-b", zoneType: "graveyard", ownerSeatId: opponent, visibility: "visible", objects: [], orderKnown: true },
      { handle: "z-bf", zoneType: "battlefield", ownerSeatId: null, visibility: "visible", objects: [], orderKnown: false },
      { handle: "z-stack", zoneType: "stack", ownerSeatId: null, visibility: "visible", objects: [], orderKnown: true },
      { handle: "z-exile", zoneType: "exile", ownerSeatId: null, visibility: "visible", objects: [], orderKnown: false },
      { handle: "z-cmd", zoneType: "command", ownerSeatId: null, visibility: "visible", objects: [], orderKnown: false },
      { handle: "z-ante", zoneType: "ante", ownerSeatId: null, visibility: "visible", objects: [], orderKnown: false },
      { handle: "z-awol", zoneType: "absolutely-removed", ownerSeatId: null, visibility: "visible", objects: [], orderKnown: false },
    ],
    visibleObjects: [],
    stack: [],
    turn: {
      number: "1",
      activeSeatIds: [viewer],
      phase: "precombat-main",
      step: "precombat-main",
      prioritySeatIds: [viewer],
    },
    decisions: [],
  });
  const facts = {
    basis,
    viewer,
    roster,
    throughSequence: "1",
    visibleObjects: [],
    knownIdentities: [],
    orderedZones: ["z-gy-a", "z-gy-b", "z-stack"],
    authorizedFullDisclosure: false,
    creatureTypeMembers: [],
    abilityBindings: [],
  };
  expect(validPlayerSnapshot(snapshot, facts)).toBe(true);
  const withCommanderHistory = (damage: object) => ({
    ...snapshot,
    players: snapshot.players.map(player => player.seatId === viewer
      ? { ...player, otherCommanderDamage: [damage] }
      : player),
  });
  const hit = { seatId: opponent, amount: "5" };
  expect(validPlayerSnapshot(playerSnapshotSchema.parse(withCommanderHistory(hit)), facts)).toBe(true);
  expect(playerSnapshotSchema.safeParse(withCommanderHistory({ ...hit, handle: "hidden" })).success).toBe(false);
  expect(validPlayerSnapshot(playerSnapshotSchema.parse(withCommanderHistory({
    ...hit, seatId: "00000000-0000-4000-8000-000000000099",
  })), facts)).toBe(false);
  const archenemy = {
    sharedLife: true,
    seatId: viewer, deckSize: 9, current: "Roots of All Evil",
    ongoing: ["The Very Soil Shall Shake"], departed: ["Look Skyward and Despair"],
  };
  expect(playerSnapshotSchema.parse({ ...snapshot, archenemy }).archenemy).toEqual(archenemy);
  expect(playerSnapshotSchema.safeParse({
    ...snapshot, archenemy: { ...archenemy, deck: ["hidden"] },
  }).success).toBe(false);
  const planechase = {
    nextRollCost: 2, rollsThisTurn: 3, lastRoll: "planeswalk",
    deckSize: 39, canRoll: false, departed: ["Gavony"],
  };
  expect(playerSnapshotSchema.parse({ ...snapshot, planechase }).planechase).toEqual(planechase);
  expect(playerSnapshotSchema.safeParse({
    ...snapshot, planechase: { ...planechase, deck: ["hidden"] },
  }).success).toBe(false);
  // The viewer can see an unrevealed personal role but cannot receive someone else's.
  const privateRoles = playerSnapshotSchema.parse({
    ...snapshot,
    players: snapshot.players.map((player) => ({ ...player, kingdomsRole: "bandit" })),
  });
  expect(validPlayerSnapshot(privateRoles, facts)).toBe(false);
  const publicOpponent = playerSnapshotSchema.parse({
    ...privateRoles,
    players: privateRoles.players.map((player) => player.seatId === viewer
      ? player
      : { ...player, kingdomsRole: "king", kingdomsRevealed: true }),
  });
  expect(validPlayerSnapshot(publicOpponent, facts)).toBe(true);
});

test("staged shared-team attackers and blockers admit decline only when allowRestart is true", () => {
  const viewer = "00000000-0000-4000-8000-000000000001";
  const opponent = "00000000-0000-4000-8000-000000000002";
  const roster = [viewer, opponent];
  const basis = {
    gameId: viewer,
    contextId: opponent,
    epoch: "0",
    revision: "9",
  };
  const declineCommand = (decision: string) =>
    playerCommandSchema.parse({
      requestId: viewer,
      basis,
      action: {
        kind: "choose",
        decision,
        response: { kind: "decline" },
      },
    });
  const attackersNoRestart = playerDecisionSchema.parse({
    basis,
    decision: "dec-atk-0",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "declare-attackers",
    deadlineAt: null,
    domain: {
      kind: "attackers",
      choices: [{ attacker: "obj-1", defenders: [{ kind: "seat", seatId: opponent }] }],
      required: [],
    },
  });
  const attackersWithRestart = playerDecisionSchema.parse({
    basis,
    decision: "dec-atk-1",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "declare-attackers",
    deadlineAt: null,
    domain: {
      kind: "attackers",
      allowRestart: true,
      choices: [{ attacker: "obj-1", defenders: [{ kind: "seat", seatId: opponent }] }],
      required: [],
    },
  });
  const blockersNoRestart = playerDecisionSchema.parse({
    basis,
    decision: "dec-blk-0",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "declare-blockers",
    deadlineAt: null,
    domain: {
      kind: "blockers",
      choices: [{ blocker: "obj-2", attackers: ["obj-1"], minimum: "0", maximum: "1" }],
      required: [],
    },
  });
  const blockersWithRestart = playerDecisionSchema.parse({
    basis,
    decision: "dec-blk-1",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "declare-blockers",
    deadlineAt: null,
    domain: {
      kind: "blockers",
      allowRestart: true,
      choices: [{ blocker: "obj-2", attackers: ["obj-1"], minimum: "0", maximum: "1" }],
      required: [],
    },
  });
  expect(validPlayerDecision(attackersNoRestart, basis, viewer, roster)).toBe(true);
  expect(validPlayerDecision(attackersWithRestart, basis, viewer, roster)).toBe(true);
  expect(validPlayerDecision(blockersNoRestart, basis, viewer, roster)).toBe(true);
  expect(validPlayerDecision(blockersWithRestart, basis, viewer, roster)).toBe(true);
  expect(validPlayerChoice(attackersNoRestart, declineCommand("dec-atk-0"), viewer, roster)).toBe(false);
  expect(validPlayerChoice(attackersWithRestart, declineCommand("dec-atk-1"), viewer, roster)).toBe(true);
  expect(validPlayerChoice(blockersNoRestart, declineCommand("dec-blk-0"), viewer, roster)).toBe(false);
  expect(validPlayerChoice(blockersWithRestart, declineCommand("dec-blk-1"), viewer, roster)).toBe(true);
});

test("the copy preview references only the affected stack entry and public targets", () => {
  const roster = [
    "00000000-0000-4000-8000-000000000001",
    "00000000-0000-4000-8000-000000000002",
  ] as const;
  const [viewer, opponent] = roster;
  const preview = { source: "spell", index: 1, targets: [
    { kind: "object", handle: "creature" }, { kind: "seat", seatId: viewer },
  ] };
  const decision = playerDecisionSchema.parse({
    basis: { gameId: viewer, contextId: opponent, epoch: "0", revision: "4" },
    decision: "copy", respondingSeatIds: [viewer], visibility: "responding-seat",
    kind: "copy-targets", copyPreview: preview, deadlineAt: null,
    domain: { kind: "options", query: null, options: [
      { handle: "keep", label: "Keep", copyChoice: { kind: "retain" } },
    ] },
  });
  const objects = new Set(["creature"]);
  const stack = new Set(["spell"]);
  expect(playerDecisionReferences(decision, objects, stack, roster)).toBe(true);
  expect(playerDecisionReferences(decision, objects, new Set(), roster)).toBe(false);
  expect(playerDecisionReferences(decision, new Set(), stack, roster)).toBe(false);
  expect(playerDecisionSchema.safeParse({ ...decision, copyPreview: { ...preview, index: 2 } }).success).toBe(false);
});

test("build109 wire parity enforces cast-mode mutual exclusion, unique fixedTargets, and library-search restriction groups", () => {
  const viewer = "00000000-0000-4000-8000-000000000001";
  const basis = { gameId: viewer, contextId: viewer, epoch: "0", revision: "1" };
  const targetA = { kind: "object", handle: "obj-a" } as const;
  // PlayerCastMode rejects both target and targets, and duplicate targets on activate-modal-ability.
  expect(playerActionSchema.safeParse({
    kind: "activate-modal-ability",
    source: "obj-src",
    ability: "ab-0",
    modes: [{ mode: 0, target: targetA, targets: [targetA] }],
    payment: null,
  }).success).toBe(false);
  expect(playerActionSchema.safeParse({
    kind: "activate-modal-ability",
    source: "obj-src",
    ability: "ab-0",
    modes: [{ mode: 0, target: null, targets: [targetA, targetA] }],
    payment: null,
  }).success).toBe(false);
  expect(playerChoiceSchema.safeParse({
    kind: "impulse-cast",
    modes: [{ mode: 0, target: targetA, targets: [targetA] }],
    target: null,
    payment: null,
  }).success).toBe(false);
  // ImpulseCast fixedTargets rejects duplicates inside a clause.
  expect(playerDecisionSchema.safeParse({
    basis,
    decision: "dec-imp",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "impulse-cast",
    deadlineAt: null,
    domain: {
      kind: "impulse-cast",
      spell: "obj-spell",
      targetRequired: false,
      targets: [],
      generic: "0",
      required: [],
      fixedTargets: [[targetA, targetA]],
    },
  }).success).toBe(false);
  // LibrarySearch restriction enforces groups.length === eligible.length and per-row uniqueness.
  const baseSearch = {
    basis,
    decision: "dec-lib",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "library-search",
    deadlineAt: null,
    domain: {
      kind: "library-search",
      inspected: ["Card A"],
      eligible: [{ handle: "obj-a", label: "Card A" }],
    },
  };
  expect(playerDecisionSchema.safeParse({
    ...baseSearch,
    domain: { ...baseSearch.domain, restriction: { kind: "different-names", groups: [[1], [2]] } },
  }).success).toBe(false);
  expect(playerDecisionSchema.safeParse({
    ...baseSearch,
    domain: { ...baseSearch.domain, restriction: { kind: "different-names", groups: [[1, 1]] } },
  }).success).toBe(false);
  expect(playerDecisionSchema.safeParse({
    ...baseSearch,
    domain: { ...baseSearch.domain, restriction: { kind: "different-names", groups: [[1]] } },
  }).success).toBe(true);
});

test("build110 wire parity fixes pay-to-ignore-static offers, full counter kinds, prompt/payment/restricted-mana/identity checks", () => {
  const fixture = artifact.cases.find(item => item.name === "view-partial-mixed-disclosure")!;
  const facts = context.parse("context" in fixture ? fixture.context : undefined);
  const raw = parseStrictJson(fixture.wire);
  if (!raw.success || !facts.throughSequence) throw Error("missing snapshot fixture");
  const snapshot = playerSnapshotSchema.parse(raw.value);
  const snapFacts = { ...facts, throughSequence: facts.throughSequence! };

  // 1. pay-to-ignore-static actionOffer (with taps) must validate in validPlayerSnapshot.
  const manaSource = snapshot.visibleObjects.find(o => o.abilities.some(a => a.kind === "mana"));
  const manaAbility = manaSource?.abilities.find(a => a.kind === "mana");
  const payToIgnoreOffer = {
    action: {
      kind: "pay-to-ignore-static" as const,
      source: "o-face",
      ability: 0,
      payment: { spend: [{ color: "green" as const, amount: "1" }] },
    },
    ...(manaSource && manaAbility ? { taps: [{ source: manaSource.handle, ability: manaAbility.handle }] } : {}),
  };
  expect(validPlayerSnapshot(
    playerSnapshotSchema.parse({ ...snapshot, actionOffers: [payToIgnoreOffer] }),
    snapFacts,
  )).toBe(true);
  expect(validPlayerSnapshot(
    playerSnapshotSchema.parse({
      ...snapshot,
      actionOffers: [{ ...payToIgnoreOffer, action: { ...payToIgnoreOffer.action, source: "o-missing" } }],
    }),
    snapFacts,
  )).toBe(false);

  // 2. Full PlayerCounterKind coverage (all unit variants + pt-delta + custom) and allows matching.
  const viewer = "00000000-0000-4000-8000-000000000001";
  const basis = { gameId: viewer, contextId: viewer, epoch: "0", revision: "1" };
  const counterDecision = playerDecisionSchema.parse({
    basis,
    decision: "dec-cnt",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "counter-removal",
    deadlineAt: null,
    domain: {
      kind: "counter-removal",
      permanent: "obj-1",
      maximum: 4,
      available: [
        { kind: "oil", count: 2 },
        { kind: "finality", count: 1 },
        { kind: { "pt-delta": { power: 2, toughness: -1 } }, count: 2 },
        { kind: { custom: "acorn" }, count: 1 },
      ],
    },
  });
  const counterReply = playerChoiceSchema.parse({
    kind: "counter-removal",
    counters: [
      { kind: "oil", count: 1 },
      { kind: { "pt-delta": { power: 2, toughness: -1 } }, count: 1 },
      { kind: { custom: "acorn" }, count: 1 },
    ],
  });
  const counterCmd = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: { kind: "choose", decision: "dec-cnt", response: counterReply },
  });
  expect(validPlayerChoice(counterDecision, counterCmd, viewer, [viewer])).toBe(true);
  expect(playerChoiceSchema.safeParse({
    kind: "counter-removal",
    counters: [
      { kind: { custom: "acorn" }, count: 1 },
      { kind: { custom: "acorn" }, count: 1 },
    ],
  }).success).toBe(false);
  expect(playerChoiceSchema.safeParse({
    kind: "counter-removal",
    counters: [{ kind: { custom: "bad\nctrl" }, count: 1 }],
  }).success).toBe(false);

  // 3. PlayerPromptDomain refinements.
  expect(playerPromptDomainSchema.safeParse({
    kind: "objects", candidates: ["a"], minimum: "2", maximum: "1", hidden: false,
  }).success).toBe(false);
  expect(playerPromptDomainSchema.safeParse({
    kind: "players", seats: [viewer], minimum: 2, maximum: 1,
  }).success).toBe(false);
  expect(playerPromptDomainSchema.safeParse({
    kind: "options",
    options: [{ handle: "opt-1", label: "One" }, { handle: "opt-1", label: "Dup" }],
    minimum: 1,
    maximum: 1,
    allowRepeat: false,
  }).success).toBe(false);
  expect(playerPromptDomainSchema.safeParse({
    kind: "options", options: [{ handle: "opt-1", label: "One" }], minimum: 2, maximum: 1, allowRepeat: false,
  }).success).toBe(false);
  expect(playerPromptDomainSchema.safeParse({
    kind: "number", minimum: "5", maximum: "2",
  }).success).toBe(false);
  expect(playerPromptDomainSchema.safeParse({
    kind: "card-name", nonlandOnly: true, creatureOnly: true,
  }).success).toBe(false);

  // 4. Payment.payerSeatId validated inside validPlayerDecision.
  const outsider = "00000000-0000-4000-8000-000000000099";
  const paymentDecision = playerDecisionSchema.parse({
    basis,
    decision: "dec-pay",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "resolution-payment",
    deadlineAt: null,
    domain: {
      kind: "payment",
      payerSeatId: outsider,
      minimumSpend: [],
      maximumSpend: [{ color: "green", amount: "1" }],
      total: "1",
      allowDecline: true,
    },
  });
  expect(validPlayerDecision(paymentDecision, basis, viewer, [viewer], false)).toBe(false);

  // 5. PlayerObjectIdentity::Known rejects both definitionId and customCardRevisionId.
  const knownObj = snapshot.visibleObjects.find(o => o.identity.kind === "known")!;
  expect(playerSnapshotSchema.safeParse({
    ...snapshot,
    visibleObjects: snapshot.visibleObjects.map(o => o.handle === knownObj.handle ? {
      ...o,
      identity: {
        ...o.identity,
        definitionId: viewer,
        customCardRevisionId: outsider,
      },
    } : o),
  }).success).toBe(false);

  // 6. validProjectedMana validates additionalRestriction creatureType against facts.
  const restrictedSnap = playerSnapshotSchema.parse({
    ...snapshot,
    players: snapshot.players.map((p, idx) => idx === 0 ? {
      ...p,
      manaPool: [{ color: "green", amount: "1" }],
      restrictedMana: [{
        color: "green",
        amount: "1",
        restriction: "creature-spell",
        additionalRestriction: {
          restriction: "creature-spell-of-type",
          creatureType: "UnknownNonexistentType",
        },
      }],
    } : p),
  });
  expect(validPlayerSnapshot(restrictedSnap, snapFacts)).toBe(false);
});

test("build112 wire parity validates PlayerManaSpendPolicy, CR 101.2 colorlessOnly precedence, and Payment with manaSpend", () => {
  const viewer = "00000000-0000-4000-8000-000000000001";
  const basis = { gameId: viewer, contextId: viewer, epoch: "0", revision: "1" };

  // Schema rejects empty policy and colorlessOnly with non-empty `to`.
  expect(playerManaSpendPolicySchema.safeParse({}).success).toBe(false);
  expect(
    playerManaSpendPolicySchema.safeParse({
      conversions: [{ from: ["blue"], to: ["red"], colorlessOnly: true }],
    }).success,
  ).toBe(false);

  // Celestial Dawn + Chromatic Orrery (CR 101.2: colorlessOnly beats anyColor!).
  const dawnPlusOrrery = playerManaSpendPolicySchema.parse({
    anyColor: true,
    conversions: [
      { from: ["white"] },
      { from: ["blue", "black", "red", "green"], colorlessOnly: true },
    ],
  });
  expect(canPayManaPip("blue", "blue", dawnPlusOrrery)).toBe(false);
  expect(canPayManaPip("blue", "red", dawnPlusOrrery)).toBe(false);
  expect(canPayManaPip("blue", "colourless", dawnPlusOrrery)).toBe(true);
  expect(canPayManaPip("white", "blue", dawnPlusOrrery)).toBe(true);
  expect(canPayManaPip("white", "colourless", dawnPlusOrrery)).toBe(true);

  expect(
    satisfiesManaSpend(
      [{ color: "blue", amount: "1" }],
      [{ color: "blue", amount: "1" }],
      dawnPlusOrrery,
    ),
  ).toBe(false);
  expect(
    satisfiesManaSpend(
      [{ color: "blue", amount: "1" }],
      [{ color: "white", amount: "1" }],
      dawnPlusOrrery,
    ),
  ).toBe(true);
  expect(
    satisfiesManaSpend(
      [{ color: "colourless", amount: "1" }],
      [{ color: "blue", amount: "1" }],
      dawnPlusOrrery,
    ),
  ).toBe(true);

  const assigned = assignRequiredManaSpend(
    [{ color: "blue", amount: 1 }],
    new Map([
      ["blue", 1],
      ["white", 1],
    ]),
    dawnPlusOrrery,
  );
  expect(assigned).toEqual(new Map([["white", 1]]));

  // Payment domain with Celestial Dawn manaSpend accepts {W} for {U} and rejects {U} for {U}.
  const paymentDecision = playerDecisionSchema.parse({
    basis,
    decision: "dec-dawn-pay",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "cast-recovery",
    deadlineAt: null,
    domain: {
      kind: "payment",
      minimumSpend: [{ color: "blue", amount: "1" }],
      maximumSpend: [
        { color: "white", amount: "1" },
        { color: "blue", amount: "1" },
      ],
      total: "1",
      allowDecline: true,
      manaSpend: {
        conversions: [
          { from: ["white"] },
          { from: ["blue", "black", "red", "green"], colorlessOnly: true },
        ],
      },
    },
  });
  expect(validPlayerDecision(paymentDecision, basis, viewer, [viewer], false)).toBe(true);
  const payWithWhite = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: {
      kind: "choose",
      decision: "dec-dawn-pay",
      response: {
        kind: "pay",
        payment: { spend: [{ color: "white", amount: "1" }] },
      },
    },
  });
  const payWithBlue = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: {
      kind: "choose",
      decision: "dec-dawn-pay",
      response: {
        kind: "pay",
        payment: { spend: [{ color: "blue", amount: "1" }] },
      },
    },
  });
  expect(validPlayerChoice(paymentDecision, payWithWhite, viewer, [viewer])).toBe(true);
  expect(validPlayerChoice(paymentDecision, payWithBlue, viewer, [viewer])).toBe(false);
});

test("build113 wire parity covers non-transitive Edmonds-Karp conversions, AttackCost manaSpend, and ImpulseCast genericOffset/minimumTotal", () => {
  const viewer = "00000000-0000-4000-8000-000000000001";
  const basis = { gameId: viewer, contextId: viewer, epoch: "0", revision: "1" };

  // 1. Non-transitive chain W->R + R->U: {W:1, R:1} must legally pay {R}{U}.
  const chainPolicy = playerManaSpendPolicySchema.parse({
    conversions: [
      { from: ["white"], to: ["red"] },
      { from: ["red"], to: ["blue"] },
    ],
  });
  expect(
    satisfiesManaSpend(
      [
        { color: "red", amount: "1" },
        { color: "blue", amount: "1" },
      ],
      [
        { color: "white", amount: "1" },
        { color: "red", amount: "1" },
      ],
      chainPolicy,
    ),
  ).toBe(true);
  expect(
    assignRequiredManaSpend(
      [
        { color: "red", amount: 1 },
        { color: "blue", amount: 1 },
      ],
      new Map([
        ["white", 1],
        ["red", 1],
      ]),
      chainPolicy,
    ),
  ).toEqual(
    new Map([
      ["white", 1],
      ["red", 1],
    ]),
  );

  // 2. AttackCost with manaSpend (Chromatic Orrery) accepts {G} for Norn's Annex {W/P}.
  const attackCostWithPolicy = playerDecisionSchema.parse({
    basis,
    decision: "dec-atk-tax",
    respondingSeatIds: [viewer],
    visibility: "public",
    kind: "declare-attackers",
    deadlineAt: null,
    domain: {
      kind: "attack-cost",
      generic: "0",
      whitePhyrexian: "1",
      manaSpend: { anyColor: false },
    },
  });
  const attackCostNoPolicy = playerDecisionSchema.parse({
    ...attackCostWithPolicy,
    domain: {
      kind: "attack-cost",
      generic: "0",
      whitePhyrexian: "1",
    },
  });
  const payAttackWithGreen = playerCommandSchema.parse({
    requestId: viewer,
    basis,
    action: {
      kind: "choose",
      decision: "dec-atk-tax",
      response: {
        kind: "pay-attack-cost",
        lifeSymbols: "0",
        payment: { spend: [{ color: "green", amount: "1" }] },
      },
    },
  });
  expect(validPlayerChoice(attackCostWithPolicy, payAttackWithGreen, viewer, [viewer])).toBe(true);
  expect(validPlayerChoice(attackCostNoPolicy, payAttackWithGreen, viewer, [viewer])).toBe(false);

  // 3. ImpulseCast with genericOffset & minimumTotal parses cleanly.
  const impDecision = playerDecisionSchema.parse({
    basis,
    decision: "dec-imp-off",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "optional-effect",
    deadlineAt: null,
    domain: {
      kind: "impulse-cast",
      spell: "sp-1",
      allowsX: true,
      xManaSymbols: 1,
      generic: "2",
      genericOffset: "-3",
      minimumTotal: "3",
      required: [{ color: "red", amount: "1" }],
      targetRequired: false,
      targets: [],
    },
  });
  expect(validPlayerDecision(impDecision, basis, viewer, [viewer], false)).toBe(true);

  // 4. Build 114 (R8-R7-D1): alternativePrice.genericOffset parses cleanly, while entwinePrice rejects it.
  const altOffDecision = playerDecisionSchema.parse({
    basis,
    decision: "dec-imp-alt-off",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    kind: "optional-effect",
    deadlineAt: null,
    domain: {
      kind: "impulse-cast",
      spell: "sp-street-spasm",
      allowsX: true,
      xManaSymbols: 1,
      allowsAlternative: true,
      alternativeTargetless: true,
      alternativePrice: {
        xManaSymbols: 2,
        generic: "1",
        genericOffset: "-2",
        required: [{ color: "red", amount: "2" }],
      },
      generic: "2",
      genericOffset: "-3",
      minimumTotal: "3",
      required: [{ color: "red", amount: "1" }],
      targetRequired: true,
      targets: [],
    },
  });
  expect(validPlayerDecision(altOffDecision, basis, viewer, [viewer], false)).toBe(true);
  expect(() =>
    playerDecisionSchema.parse({
      basis,
      decision: "dec-bad-entwine-off",
      respondingSeatIds: [viewer],
      visibility: "responding-seat",
      kind: "optional-effect",
      deadlineAt: null,
      domain: {
        kind: "impulse-cast",
        spell: "sp-entwine",
        generic: "1",
        required: [],
        targetRequired: false,
        targets: [],
        modes: {
          entwineIndex: 0,
          entwinePrice: { generic: "2", genericOffset: "-1", required: [] },
          minimum: 1,
          maximum: 1,
          allowRepeat: false,
          modes: [{ index: 0, targetRequired: false, targets: [] }],
        },
      },
    }),
  ).toThrow();
});
