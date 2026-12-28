import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { expect } from "@playwright/test";
import { previewSnapshot } from "../src/match/preview-table.ts";
import {
  apiError,
  apiSuccess,
  CORS_HEADERS,
  makeUuid,
  type PlayE2eRuntime,
} from "./playwright-harness.ts";

const accountId = makeUuid(2);
const eventId = makeUuid(8);
const participantId = makeUuid(9);
type HubDetail = ReturnType<typeof eventFrame>["detail"];
type ObservedWindow = Window & { observedHub?: HubDetail };
const hub = `/events/${eventId}/hub`;
const appearance = {
  backId: makeUuid(4),
  diceId: makeUuid(6),
  sleeveId: null,
  playmatId: null,
};

// An eight-player Swiss event. Our table finishes before the other three
// each round, including the final round when the update must still wait.
function eventFrame(round: number, won: boolean, complete: boolean) {
  const state = complete ? "completed" : "running";
  const title = "Weekly tournament";
  const tables = [
    [
      [0, 1],
      [2, 3],
      [4, 5],
      [6, 7],
    ],
    [
      [0, 2],
      [4, 6],
      [1, 3],
      [5, 7],
    ],
    [
      [0, 4],
      [1, 2],
      [5, 6],
      [3, 7],
    ],
  ] as const;
  return {
    session: {
      activeMatch: null,
      activeSyncEvent: complete
        ? null
        : {
            eventId,
            title,
            state,
            playMode: "open",
            cardSource: "constructed",
            tournamentStructure: "swiss",
            currentRound: round,
            totalRounds: 3,
            isHost: false,
            hostIsSpectator: false,
            participantId,
            seatIndex: 0,
          },
    },
    detail: {
      event: {
        id: eventId,
        title,
        state,
        current_round: round,
        total_rounds: 3,
        tournament_structure: "swiss",
        play_mode: "open",
        origin: "player",
        host_account_id: makeUuid(102),
        card_source: "constructed",
        target_seats: 8,
      },
      participants: Array.from({ length: 8 }, (_, i) => ({
        id: makeUuid(9 + 100 * i),
        account_id: makeUuid(2 + 100 * i),
        username: `Player${i + 1}`,
        seat_index: i,
        is_self: i === 0,
        controller_kind: "human",
        final_rank: complete ? [1, 3, 5, 7, 2, 4, 6, 8][i] : null,
      })),
      pairings: tables.slice(0, round).flatMap((pairs, r) =>
        pairs.map(([a, b], i) => {
          const finished = r + 1 < round || complete || (a === 0 && won);
          return {
            id: makeUuid(800 + 10 * r + i),
            round_number: r + 1,
            table_number: i + 1,
            participant_a_id: makeUuid(9 + 100 * a),
            participant_b_id: makeUuid(9 + 100 * b),
            state: finished ? "completed" : "pending",
            a_game_wins: finished ? 2 : 0,
            b_game_wins: 0,
            winner_participant_id: finished ? makeUuid(9 + 100 * a) : null,
          };
        }),
      ),
      prizeSlots: [],
    },
  };
}

export async function verifyTournamentUpdate(
  runtime: PlayE2eRuntime,
  desktop: Parameters<PlayE2eRuntime["withAuthedPage"]>[0],
  calls: string[],
  scenario: "uninterrupted" | "disconnect",
  publish: () => void,
) {
  const disconnect = scenario === "disconnect";
  let offline = false;
  let interruptSeatRead = false;
  let round = 1,
    won = false,
    complete = false;
  const match = () => makeUuid(1000 + round);
  const snapshot = previewSnapshot(2);
  let revision = snapshot.basis.revision;
  const game = () => makeUuid(2000 + round);
  const contextId = () => makeUuid(3000 + round);
  const envelope = () => {
    const basis = {
      ...snapshot.basis,
      gameId: game(),
      contextId: contextId(),
      revision,
    };
    return {
      kind: "snapshot",
      snapshot: { ...snapshot, basis, throughEventSequence: revision },
      cursor: {
        basis,
        viewerSeatId: snapshot.viewerSeatId,
        throughEventSequence: revision,
        token: "tournament-test",
      },
      presentation: {
        seats: snapshot.players.map(({ seatId }) => ({ seatId, appearance })),
      },
    };
  };
  const count = (name: string) => calls.filter((call) => call === name).length;
  const verified: number[] = [];
  // Optionally replay local database snapshots (paired, waiting for each round,
  // then completed) and save screenshots beside them for review.
  const report = process.env["SPELLWAKE_TEST_TOURNAMENT_REPORT"];
  const frames: ReturnType<typeof eventFrame>[] | undefined = report
    ? JSON.parse(readFileSync(`${report}/swiss-rounds.json`, "utf8"))
    : undefined;
  await runtime.withAuthedPage(
    {
      ...desktop,
      extraRoutes: async (context) => {
        await desktop.extraRoutes?.(context);
        await context.route(runtime.origin + "/closed", (route) =>
          route.fulfill({ contentType: "text/html", body: "<!doctype html>" }),
        );
        await context.route("**/*.glb*", (route) => route.continue());
        // Playwright's fulfilled response ends immediately. Keep just the
        // simulated table stream open on the same clock as the real watchdog.
        await context.addInitScript((eventUrl) => {
          const fetch = window.fetch.bind(window);
          Object.assign(window, {
            async fetch(input: RequestInfo | URL, init?: RequestInit) {
              const response = await fetch(input, init);
              // Observe the actual browser response before the app consumes it.
              // A later DevTools body lookup can lose a completed response
              // during navigation or under heavy rendering.
              if (response.url === eventUrl && response.status === 200) {
                const body = await response.clone().json();
                (window as ObservedWindow).observedHub = body.data;
              }
              if (
                !response.headers
                  .get("content-type")
                  ?.startsWith("text/event-stream")
              )
                return response;
              const first = new Uint8Array(await response.arrayBuffer());
              const heartbeat = new TextEncoder().encode(": keepalive\n\n");
              let timer: number;
              const stream = new ReadableStream<Uint8Array>({
                start(controller) {
                  controller.enqueue(first);
                  timer = window.setInterval(
                    () => controller.enqueue(heartbeat),
                    5000,
                  );
                  init?.signal?.addEventListener(
                    "abort",
                    () => {
                      window.clearInterval(timer);
                      if (
                        controller.desiredSize !== null &&
                        controller.desiredSize > 0
                      )
                        controller.close();
                    },
                    { once: true },
                  );
                },
                cancel() {
                  window.clearInterval(timer);
                },
              });
              return new Response(stream, { headers: response.headers });
            },
          });
        }, `${runtime.apiOrigin}/v1/events/${eventId}`);
        await context.route(
          `${runtime.apiOrigin}/v1/games/*/stream`,
          async (route) => {
            if (route.request().method() === "OPTIONS")
              return route.fulfill({ status: 204, headers: CORS_HEADERS });
            await route.fulfill({
              status: 200,
              headers: {
                ...CORS_HEADERS,
                "content-type": "text/event-stream; charset=utf-8",
              },
              body: `data: ${JSON.stringify(apiSuccess(envelope()).body)}\n\n`,
            });
          },
        );
        // Browser offline mode alone doesn't block Playwright-fulfilled requests.
        await context.route(`${runtime.apiOrigin}/**`, (route) =>
          offline ? route.abort("internetdisconnected") : route.fallback(),
        );
      },
      answer(method, url, body, bearer) {
        const path = url.pathname;
        if (bearer !== desktop.token)
          return desktop.answer(method, url, body, bearer);
        const frame = frames
          ? frames[complete ? 6 : (round - 1) * 2 + Number(won)]!
          : eventFrame(round, won, complete);
        if (path === "/v1/me/system-announcements") {
          return apiSuccess({ accountId, items: [], olderIds: [] });
        }
        if (path.startsWith("/v1/social/event-invitations/")) {
          return apiSuccess([]);
        }
        if (path === "/v1/me/active-session") {
          if (interruptSeatRead) {
            interruptSeatRead = false;
            return apiError("Connection interrupted", 503);
          }
          verified.push(frame.session.activeSyncEvent?.currentRound ?? 0);
          const pairing = frame.detail.pairings.find(
            (p) =>
              p.round_number === round && p.participant_a_id === participantId,
          );
          return apiSuccess({
            ...frame.session,
            activeMatch:
              !won && pairing
                ? {
                    matchId: match(),
                    state: "active",
                    mode: "open",
                    structure: "bo1",
                    eventId,
                    eventPairingId: pairing.id,
                  }
                : null,
          });
        }
        if (path === `/v1/events/${eventId}`) {
          const pairings = frame.detail.pairings.map((p) =>
            p.round_number === round && p.participant_a_id === participantId
              ? {
                  ...p,
                  match_id: match(),
                  game_id: game(),
                  state: won ? "completed" : "playing",
                }
              : p,
          );
          return apiSuccess({ ...frame.detail, pairings });
        }
        if (path === `/v1/games/${game()}/reconnect`) {
          const { snapshot, cursor } = envelope();
          return apiSuccess({ snapshot, cursor, receipts: [] });
        }
        if (path === `/v1/games/${game()}/view`)
          return apiSuccess({ snapshot: envelope().snapshot });
        if (method === "POST" && path === `/v1/games/${game()}/commands`) {
          const next = envelope().snapshot;
          next.basis.revision = String(Number(revision) + 1);
          next.throughEventSequence = next.basis.revision;
          next.turn = {
            ...snapshot.turn!,
            prioritySeatIds: [snapshot.players[1]!.seatId],
          };
          return apiSuccess({
            requestId: (body as { requestId: string }).requestId,
            actorSeatId: snapshot.viewerSeatId,
            basis: next.basis,
            snapshot: next,
          });
        }
        if (path === `/v1/matches/${match()}/games`)
          return apiSuccess({
            accountId,
            matchId: match(),
            items: [
              {
                id: game(),
                contextId: contextId(),
                gameIndex: "0",
                state: won ? "completed" : "active",
                acceptedRevision: revision,
                result: won
                  ? {
                      id: makeUuid(4000 + round),
                      outcome: "win",
                      winnerSeatIds: [snapshot.viewerSeatId],
                      endReason: "native_concession",
                    }
                  : null,
              },
            ],
            nextCursor: null,
          });
        if (path === `/v1/matches/${match()}`)
          return apiSuccess({
            accountId,
            ownSeatId: snapshot.viewerSeatId,
            result: null,
            match: {
              id: match(),
              formatId: makeUuid(10),
              profileId: makeUuid(11),
              mode: "open",
              competitive: false,
              structure: "bo1",
              state: won ? "completed" : "active",
              revision: "1",
              startedAt: "2026-01-01T00:00:00Z",
              currentGameId: won ? null : game(),
              reservedGameId: null,
              availability: "available",
              availabilityRevision: "1",
            },
          });
        if (path.startsWith(`/v1/matches/${match()}/`))
          return apiSuccess({
            accountId,
            matchId: match(),
            items: [],
            nextCursor: null,
          });
        if (path === "/v1/catalogue/resolve")
          return apiSuccess({ cards: [], printings: [] });
        return desktop.answer(method, url, body, bearer);
      },
    },
    async ({ page, context, sent }) => {
      // Keep the real table responsive under SwiftShader while the test clock
      // advances through five minutes of updater polls.
      if (
        process.platform === "linux" &&
        process.env["GITHUB_ACTIONS"] === "true"
      ) {
        await page.setViewportSize({ width: 800, height: 600 });
      }
      // Disable entrance/logo motion so modal actions settle immediately under
      // fake-clock ticks and CI software rendering.
      await page.emulateMedia({ reducedMotion: "reduce" });
      await page.clock.install();
      const shot = async (name: string) => {
        if (report)
          await page.screenshot({
            path: `${report}/${disconnect ? "recovery-" : ""}${name}.png`,
          });
      };
      const streams: { path: string; cursor: unknown }[] = [];
      page.on("request", (request) => {
        if (
          !offline &&
          request.method() === "POST" &&
          request.url().endsWith("/stream")
        )
          streams.push({
            path: new URL(request.url()).pathname,
            cursor: request.postDataJSON().cursor,
          });
      });
      const gameStreams = () =>
        streams.filter(({ path }) => path === `/v1/games/${game()}/stream`);
      const pass = page.getByRole("button", { name: "Pass", exact: true });
      const table = page.locator(
        "[data-match-table][data-room-id]:not([inert])",
      );
      let downloads = 1;
      const restart = page.getByRole("dialog", { name: "Update ready" });
      const current = page.getByRole("region", { name: "Current round" });
      const uninterrupted = async () => {
        assert(!(await restart.isVisible()));
        assert(
          !(await page
            .getByRole("dialog", { name: "Update required" })
            .isVisible()),
        );
        assert.equal(count("plugin:updater|install"), 0);
        assert.equal(count("plugin:process|restart"), 0);
      };
      const setOffline = async (value: boolean) => {
        offline = value;
        await context.setOffline(value);
        await page.waitForFunction(
          (expected) => navigator.onLine === expected,
          !value,
        );
      };
      const waitForEventHubRefresh = async (
        predicate: (data: HubDetail) => boolean,
      ) => {
        const observed = () =>
          page.evaluate(() => (window as ObservedWindow).observedHub);
        await expect
          .poll(
            async () => {
              const detail = await observed();
              if (detail && predicate(detail)) return true;
              await page.clock.fastForward(3_500);
              const next = await observed();
              return next !== undefined && predicate(next);
            },
            {
              message: `Expected hub refresh for round ${round} (won=${won}, complete=${complete})`,
              timeout: 20_000,
              intervals: [200, 300, 500],
            },
          )
          .toBe(true);
      };
      const reopen = async (button: "Rejoin match" | "Rejoin Event") => {
        // Destroy the entire app, including its in-memory updater and queries.
        // Only the saved sign-in and the server's seat survive a new launch.
        await setOffline(true);
        await page.goto(runtime.origin + "/closed");
        await setOffline(false);
        // Connectivity can still be unreliable when the event resumes.
        interruptSeatRead = won;
        await page.goto(runtime.origin + "/");
        const rejoin = page.getByRole("button", { name: button, exact: true });
        downloads++;
        await expect
          .poll(() => count("plugin:updater|download"))
          .toBe(downloads);
        await expect(rejoin).toBeVisible({ timeout: 8000 });
        assert(!interruptSeatRead);
        await page.clock.fastForward(35_000);
        await uninterrupted();
        await shot(won ? "rejoin-event" : "rejoin-match");
        await rejoin.click();
      };
      await page.goto(runtime.origin + hub);
      await current.waitFor();
      await expect.poll(() => count("plugin:updater|check")).toBeGreaterThan(0);
      assert.equal(count("plugin:updater|download"), 0);
      for (const currentRound of [1, 2, 3]) {
        round = currentRound;
        won = false;
        revision = snapshot.basis.revision;
        await waitForEventHubRefresh(
          (detail) =>
            detail.event.current_round === round &&
            detail.pairings.some(
              (p) =>
                p.round_number === round &&
                p.participant_a_id === participantId &&
                p.state === "playing",
            ),
        );
        await expect(current).toContainText(`Round ${round} of 3`);
        await current.getByRole("button", { name: "Join Match" }).click();
        await page.waitForURL(
          (url) =>
            url.pathname === "/match" &&
            url.searchParams.get("match") === match() &&
            url.searchParams.get("event") === eventId,
        );
        await table.waitFor({ timeout: 60_000 });
        if (round === 1) publish();
        // Cover the five-minute update poll, advancing in sub-watchdog steps
        // so the stream heartbeat stays fresh without saturating SwiftShader.
        for (let i = 0; i < (round === 1 ? 31 : 4); i++)
          await page.clock.fastForward(10_000);
        await expect
          .poll(() => count("plugin:updater|download"))
          .toBe(downloads);
        assert.equal(gameStreams().length, 1);
        await expect(
          page
            .getByText(/Connection lost|Reconnecting…|Connection ended/)
            .first(),
        ).toBeHidden();
        await uninterrupted();
        if (round === 1 && !disconnect) await shot("round-one");
        if (disconnect && round === 1) {
          await expect(pass).toBeEnabled();
          const before = envelope().cursor;
          await setOffline(true);
          const warning = page
            .getByText("Reconnecting…", { exact: true })
            .first();
          await expect(warning).toBeVisible();
          await page.clock.fastForward(25_000);
          await expect(warning).toBeVisible();
          await expect(pass).toBeHidden();
          await uninterrupted();
          await shot("offline");
          // Simulate new server state while offline. The client must reconnect
          // from its previous cursor and play from the newer snapshot.
          revision = "14";
          await setOffline(false);
          await expect
            .poll(() => gameStreams().length, { timeout: 12000 })
            .toBe(2);
          assert.deepEqual(sent(`/v1/games/${game()}/reconnect`), [
            {
              receipts: {
                gameId: game(),
                contextId: contextId(),
                outstanding: [],
              },
              cursor: before,
            },
          ]);
          assert.deepEqual(gameStreams()[1]!.cursor, envelope().cursor);
          await expect(warning).toBeHidden();
          await expect(pass).toBeEnabled();
          await uninterrupted();
          await shot("online");
          console.log(
            "Recovered the original seat and resumed the stream at the new revision",
          );
        }
        if (disconnect && round === 2) {
          await reopen("Rejoin match");
          await table.waitFor({ timeout: 60_000 });
          const url = new URL(page.url());
          assert.equal(url.searchParams.get("match"), match());
          assert.equal(
            url.searchParams.get("event"),
            eventId,
            "Rejoin match lost the tournament return route",
          );
          await expect.poll(() => gameStreams().length).toBe(2);
          // Recovery does not grant access to another lobby or the queue.
          const blocked = await page.evaluate(
            async ({ origin, token, other }) => {
              const path = "/src/data/application-api.ts";
              const { ApplicationApi } = await import(path);
              const api = ApplicationApi.create(origin, async () => {
                throw new Error("Unexpected admission after reconnect");
              });
              return [
                await api.joinEventLobby(token, other),
                await api.enqueueMatchmaking(token, {}),
              ];
            },
            {
              origin: runtime.apiOrigin,
              token: desktop.token,
              other: makeUuid(81),
            },
          );
          const required = { status: "fail", data: { update: "required" } };
          assert.deepEqual(blocked, [required, required]);
          await uninterrupted();
          console.log(
            "Reopened Spellwake and rejoined the same round-two match",
          );
        }
        // A staged release must still allow actual game commands in each pairing.
        await expect(pass).toBeEnabled({ timeout: 60_000 });
        await pass.click({ timeout: 60_000 });
        await expect(
          page.getByRole("button", { name: /^Pass(ing…)?$/ }),
        ).toBeHidden();
        const commands = sent(`/v1/games/${game()}/commands`);
        assert.deepEqual(commands[0]?.basis, envelope().snapshot.basis);
        assert.deepEqual(
          commands.map((c) => c.action),
          [{ kind: "pass" }],
        );
        won = true;
        const leaveTable = page.getByRole("button", {
          name: "Leave table",
          exact: true,
        });
        await expect
          .poll(
            async () => {
              if (await leaveTable.isVisible()) return true;
              await page.clock.fastForward(5_000);
              return await leaveTable.isVisible();
            },
            { timeout: 30_000, intervals: [200, 300, 500] },
          )
          .toBe(true);
        await leaveTable.click({ timeout: 30_000 });
        await page.waitForURL(runtime.origin + hub);
        // Let the hub mount before advancing any polling or recovery timers.
        await current.waitFor();
        await waitForEventHubRefresh((detail) =>
          detail.pairings.some(
            (p) =>
              p.round_number === round &&
              p.participant_a_id === participantId &&
              p.state === "completed",
          ),
        );
        await expect(current.getByRole("heading")).toHaveText("Victory", {
          timeout: 20_000,
        });
        if (round === 3)
          await expect(current).toContainText("Waiting for final results");
        await expect(
          page.getByText("3 tables remaining", { exact: true }),
        ).toBeVisible();
        await page.clock.fastForward(35_000);
        await uninterrupted();
        if (disconnect && round === 2) {
          await reopen("Rejoin Event");
          await page.waitForURL(runtime.origin + hub);
          await expect(current.getByRole("heading")).toHaveText("Victory");
          await expect(current).toContainText("Round 2 of 3");
          await page.clock.fastForward(35_000);
          await uninterrupted();
          console.log(
            "Reopened between rounds and returned to the same tournament",
          );
        }
        if (!disconnect || round === 3) await shot(`waiting-${round}`);
        console.log(
          `Round ${round}: joined, finished and waited for the other tables with no restart`,
        );
      }
      // Freeze wall time before the final result enables the updater. A slow
      // render or screenshot must not consume the ten-second restart window.
      await page.clock.pauseAt(
        new Date(await page.evaluate(() => Date.now() + 5_000)),
      );
      complete = true;
      await waitForEventHubRefresh(
        (detail) => detail.event.state === "completed",
      );
      // Deliver queued query notifications and paint frames without advancing
      // the idle timer by another full polling interval.
      await expect
        .poll(async () => {
          await page.clock.runFor(32);
          return current.textContent();
        })
        .toContain("Event complete");
      await expect(current.getByRole("heading")).toHaveText("First place");
      await shot("standings");
      await page.clock.fastForward(6_000);
      await expect
        .poll(
          async () => {
            await page.clock.runFor(16);
            return restart.isVisible();
          },
          { timeout: 8000 },
        )
        .toBe(true);
      await shot("restart");
      await expect(restart.getByRole("timer")).toContainText("10 seconds");
      assert.equal(count("plugin:updater|install"), 0);
      assert.equal(verified.at(-1), 0);
      const beforeRestart = verified.length;
      await restart.getByRole("button", { name: "Restart now" }).click();
      await expect.poll(() => count("plugin:process|restart")).toBe(1);
      assert(verified.length > beforeRestart && verified.at(-1) === 0);
      assert.equal(count("plugin:updater|download"), downloads);
      assert.equal(count("plugin:updater|install"), 1);
      assert.equal(sent(`/v1/events/${eventId}/join`).length, 0);
      assert.equal(sent("/v1/queue").length, 0);
    },
  );
}
