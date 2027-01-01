import { describe, expect, test } from "bun:test";
import {
  canUseAdvanced,
  canUseBasic,
  hasIncomingMessage,
  seatPages,
  seatReady,
  startingDraft,
  teamIssue,
} from "./table-lineup";
import {
  gameModeErrorMessage,
  parseParticipant,
  parseTableSummary,
  parseChatMessage,
} from "./tables-types";
import { ApplicationApi } from "../../data/application-api";

test("table creation uses game mode terminology and preserves unrelated errors", () => {
  expect(gameModeErrorMessage("table profile unavailable")).toBe("This game mode is unavailable.");
  expect(gameModeErrorMessage("table profile does not support planechase")).toContain("game mode");
  expect(gameModeErrorMessage("targetSeats outside profile seat bounds")).toContain("game mode");
  expect(gameModeErrorMessage("Invalid deck")).toBe("Invalid deck");
});

test("teams support mixed human and bot seats, a third side and uneven groups", () => {
  const lineup = ["a", "a", "b", "b", "c", "c"].map((team, i) => ({
    teamRef: "team_" + team,
    controllerKind: i % 2 ? "ai" : "human",
  }));
  expect(teamIssue("alternating_teams", lineup)).toBeNull();
  expect(teamIssue("teams", lineup.slice(0, 5))).toBeNull();
  expect(teamIssue("alternating_teams", lineup.slice(0, 5))).toContain("equal");
  expect(teamIssue("teams", lineup.slice(0, 2))).toContain("two teams");
  expect(teamIssue("teams", [...lineup, { teamRef: null }])).toContain("every seat");
  expect(teamIssue("emperor", lineup)).toBeNull();
});

const accountId = "11111111-1111-4111-8111-111111111111";
const eventId = "22222222-2222-4222-8222-222222222222";
const participantId = "33333333-3333-4333-8333-333333333333";

describe("table lineup", () => {
  test("assigned pods only show draft preparation during drafting", () => {
    const seated = [parseParticipant({ is_self: true, seat_index: 0, pod_index: 0 })];
    for (const card_source of ["cube_draft", "booster_draft"]) {
      const table = parseTableSummary({ state: "drafting", card_source, tournament_structure: "single_match" });
      expect(startingDraft(table, seated)).toBe(true);
      expect(startingDraft({ ...table, state: "deckbuilding" }, seated)).toBe(false);
      expect(startingDraft({ ...table, state: "running" }, seated)).toBe(false);
    }
  });

  test("the host names an Emperor by participant without moving the player", async () => {
    const player = parseParticipant({
      id: participantId, team_ref: "team_b", seat_index: 4, is_emperor: true,
    });
    expect(player.isEmperor).toBe(true);
    const api = ApplicationApi.create("https://example.com", async (url, init) => {
      expect(String(url)).toBe(`https://example.com/v1/events/${eventId}/emperor`);
      expect(init?.method).toBe("POST");
      expect(JSON.parse(String(init?.body))).toEqual({ participantId });
      return Response.json({ status: "success", data: { eventId, participantId } });
    });
    expect((await api!.designateEventEmperor("test", eventId, player.id)).status).toBe("success");
  });
  test("only checked Open Play bot seats and submitted human decks are ready", () => {
    const table = parseTableSummary({ play_mode: "open", card_source: "constructed" });
    const bot = parseParticipant({ controller_kind: "ai" });
    expect(seatReady(table, bot)).toBe(false);
    expect(seatReady(table, { ...bot, isReady: true })).toBe(true);
    expect(seatReady({ ...table, cardSource: "booster_draft" }, bot)).toBe(true);
    expect(seatReady({ ...table, playMode: "collection" }, bot)).toBe(true);
    const human = parseParticipant({ is_ready: true, deck_submitted: false });
    expect(seatReady(table, human)).toBe(false);
    expect(seatReady(table, { ...human, deckSubmitted: true })).toBe(true);
  });
  test("preserves vacancies, including a gap between two occupied seats", () => {
    const table = parseTableSummary({ target_seats: 6 });
    const players = [0, 2, 4].map((seat_index) =>
      parseParticipant({ seat_index, id: String(seat_index) }),
    );
    const seats = seatPages(table, players, false, false)[0]!.seats;
    expect(seats.map((row) => row.player?.id ?? null)).toEqual([
      "0",
      null,
      "2",
      null,
      "4",
      null,
    ]);
  });
  test("registration pages never predict the 16 server-assigned pods", () => {
    const table = parseTableSummary({ target_seats: 128 });
    const players = Array.from({ length: 128 }, (_, i) =>
      parseParticipant({
        id: String(i),
        seat_index: i,
        pod_index: (i * 7 + 6) % 16,
      }),
    );
    const pages = seatPages(table, players.slice(0, 125), false, false);
    expect(pages).toHaveLength(8);
    expect(
      pages[7]!.seats.filter((s) => !s.player).map((s) => s.index),
    ).toEqual([125, 126, 127]);
    const pods = seatPages(table, players, false, true);
    expect(pods).toHaveLength(16);
    expect(pods.every((g) => g.seats.length === 8)).toBe(true);
    expect(pods[6]?.seats.map((s) => s.index)).toEqual([
      0, 16, 32, 48, 64, 80, 96, 112,
    ]);
  });
  test("blind registration shows occupied seats without loading opponents", () => {
    const table = parseTableSummary({
      target_seats: 128,
      occupiedSeats: [0, 1, 3, 12, 46],
      ownPodSeats: [3, 46],
    });
    const players = [
      parseParticipant({
        id: "self",
        is_self: true,
        seat_index: 3,
        pod_index: 3,
      }),
    ];
    const seats = seatPages(table, players, true, false)[0]!.seats;
    expect(seats[0]).toMatchObject({ anonymous: true, player: null });
    expect(seats[2]).toMatchObject({ anonymous: false, player: null });
    expect(table.allReady).toBeUndefined();
    expect(parseTableSummary({ allReady: false }).allReady).toBe(false);
    expect(parseTableSummary({ allReady: true }).allReady).toBe(true);
    const assigned = seatPages(table, players, true, true);
    expect(assigned).toHaveLength(1);
    expect(assigned[0]?.label).toBe("Your draft pod");
    expect(assigned[0]?.seats.map((s) => s.index)).toEqual([3, 46]);
  });
  test("the unread dot detects a rolling chat window and ignores self and system messages", () => {
    const incoming = (id: string) =>
      parseChatMessage({ id, sender_account_id: "friend", kind: "message" });
    const history = [incoming("a"), incoming("b")];
    expect(hasIncomingMessage(history, history, accountId)).toBe(false);
    expect(
      hasIncomingMessage(
        history,
        [incoming("a"), incoming("c"), incoming("b")],
        accountId,
      ),
    ).toBe(true);
    expect(
      hasIncomingMessage(history, [incoming("b"), incoming("c")], accountId),
    ).toBe(true);
    expect(
      hasIncomingMessage(
        history,
        [
          ...history,
          { ...incoming("c"), senderAccountId: accountId },
          { ...incoming("d"), kind: "system" },
        ],
        accountId,
      ),
    ).toBe(false);
  });
  test("one match permits multiple seats and a confirmed zero overrides Unlimited", () => {
    const quota = {
      accountId,
      tierName: "Free",
      normalUnlimited: true as const,
      displayUnlimited: false,
      dailyLimit: 3,
      usedToday: 2,
      remainingToday: 1,
      basicCooldown: false,
      resetsAt: "2026-12-12T00:00:00Z",
    };
    expect(canUseAdvanced(null)).toBe(false);
    expect(canUseBasic(null)).toBe(true);
    expect(canUseBasic(quota)).toBe(true);
    expect(canUseBasic({ ...quota, basicCooldown: true })).toBe(false);
    for (let i = 0; i < 5; i++) expect(canUseAdvanced(quota)).toBe(true);
    expect(canUseAdvanced({ ...quota, remainingToday: 0 })).toBe(false);
    expect(
      canUseAdvanced({
        ...quota,
        displayUnlimited: true,
        remainingToday: null,
      }),
    ).toBe(true);
    expect(
      canUseAdvanced({ ...quota, displayUnlimited: true, remainingToday: 0 }),
    ).toBe(false);
  });
  test("the bot API sends one placement and one in-place change without removing the participant", async () => {
    const calls: unknown[] = [];
    const api = ApplicationApi.create(
      "https://example.com",
      async (url, init) => {
        const body = JSON.parse(String(init?.body));
        calls.push([String(url), init?.method, body]);
        return Response.json({
          status: "success",
          data: { participantId, aiTier: body.aiTier },
        });
      },
    );
    expect(api).not.toBeNull();
    const added = await api!.addEventAiBotSeat("test", eventId, {
      seatIndex: 5,
      teamRef: "team_b",
      aiTier: "advanced",
    });
    const changed = await api!.setEventAiBotTier(
      "test",
      eventId,
      participantId,
      "normal",
    );
    expect(added.status).toBe("success");
    expect(changed.status).toBe("success");
    const bots = "https://example.com/v1/events/" + eventId + "/bots";
    expect(calls).toEqual([
      [bots, "POST", { seatIndex: 5, teamRef: "team_b", aiTier: "advanced" }],
      [bots + "/tier", "POST", { participantId, aiTier: "normal" }],
    ]);
  });
});
