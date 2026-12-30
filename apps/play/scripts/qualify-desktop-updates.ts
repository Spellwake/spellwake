import assert from "node:assert/strict";
import { expect } from "@playwright/test";
import { verifyTournamentUpdate } from "./qualify-tournament-update.ts";
import {
  apiError,
  apiSuccess,
  makeUuid,
  withPlayE2eRuntime,
  type PlayE2eRuntime,
} from "./playwright-harness.ts";

// Use real app routing, account state, HTTP client, and updater JS bindings.
// Replace the native IPC boundary so a check can never install or restart a runner.
await withPlayE2eRuntime(
  "desktop-updates",
  { authPort: 6294, apiPort: 6295 },
  async (runtime) => {
    const subject = makeUuid(1);
    const accountId = makeUuid(2);
    const token = "stand-in-update-owner";
    const calls: string[] = [];
    let playing = true;
    let inTournament = false;
    let available = true;
    const desktop: Parameters<PlayE2eRuntime["withAuthedPage"]>[0] = {
      token,
      subject,
      extraRoutes: async (context) => {
        await context.exposeFunction("updateCommand", (name: string) => {
          calls.push(name);
          if (name === "plugin:updater|check" && available)
            return { rid: 1, version: "1.0.1", currentVersion: "1.0.0" };
          if (name === "plugin:updater|download") return 2;
          return null;
        });
        await context.addInitScript(() => {
          Object.assign(window, {
            __TAURI_INTERNALS__: {
              transformCallback: () => 1,
              invoke: (name: string) =>
                (
                  window as unknown as {
                    updateCommand: (name: string) => Promise<unknown>;
                  }
                ).updateCommand(name),
            },
          });
        });
      },
      answer: (method, url, _body, bearer) => {
        if (bearer !== token)
          return apiError("Unexpected request", 403);
        if (method === "POST" && url.pathname === "/v1/social/presence")
          return apiSuccess({ accountId, status: "online" });
        if (method === "POST" && url.pathname === "/v1/card-pools")
          return apiSuccess({ pools: [] });
        if (method !== "GET")
          return apiError("Unexpected request", 403);
        switch (url.pathname) {
          case "/v1/session":
            return apiSuccess({
              subjectId: subject,
              sessionId: makeUuid(3),
              accountId,
              method: "google",
              state: "active",
            });
          case "/v1/onboarding":
            return apiSuccess({
              completed: true,
              starterDeckClaim: null,
              howHeard: null,
              howHeardDetail: null,
            });
          case "/v1/account":
            return apiSuccess({
              accountId,
              username: "Planeswalker",
              state: "active",
              appearanceRevision: "1",
              defaults: {
                backId: makeUuid(4),
                sleeveId: makeUuid(5),
                diceId: makeUuid(6),
                playmatId: null,
              },
              wallet: { owned: "0", held: "0", available: "0" },
            });
          case "/v1/decks":
          case "/v1/queue":
            return apiSuccess({ accountId, items: [], nextCursor: null });
          case "/v1/me/system-announcements":
            return apiSuccess({ accountId, items: [], olderIds: [] });
          case "/v1/me/active-session":
            return apiSuccess({
              activeSyncEvent: inTournament
                ? {
                    eventId: makeUuid(8),
                    title: "Weekly tournament",
                    state: "lobby",
                    playMode: "open",
                    cardSource: "constructed",
                    tournamentStructure: "swiss",
                    currentRound: 0,
                    totalRounds: 3,
                    isHost: false,
                    hostIsSpectator: false,
                    participantId: makeUuid(9),
                    seatIndex: 0,
                  }
                : null,
              activeMatch: playing
                ? {
                    matchId: makeUuid(7),
                    state: "playing",
                    mode: "open",
                    structure: "bo3",
                    eventId: null,
                    eventPairingId: null,
                  }
                : null,
            });
          default:
            return apiError("Unused route", 404);
        }
      },
    };
    await runtime.runCheck(
      "stage during play, cancel a restart on rejoin, then install once",
      async () => {
        await runtime.withAuthedPage(desktop, async ({ page, sent }) => {
          const check = (path: string, timeout?: number) =>
            page.waitForResponse(
              (r) =>
                r.request().method() === "GET" &&
                new URL(r.url()).pathname === path,
              timeout ? { timeout } : undefined,
            );
          await page.clock.install();
          const session = check("/v1/me/active-session", 45_000);
          await page.goto(runtime.origin + "/open-play/decks");
          await session;
          const rejoin = page.getByText("Rejoin active match", {
            exact: true,
          });
          await rejoin.waitFor();
          await expect
            .poll(() => calls.includes("plugin:updater|download"))
            .toBe(true);
          const countdown = page.getByRole("dialog", {
            name: "Update ready",
          });
          const runIdleCheck = async (ms: number) => {
            const queued = check("/v1/queue");
            const checkedSession = check("/v1/me/active-session");
            await page.clock.fastForward(ms);
            await queued;
            await checkedSession;
          };
          // The rejoin dialog itself prevents the idle check from starting.
          await page.clock.fastForward(6_000);
          assert.equal(
            calls.filter((name) => name === "plugin:updater|download").length,
            1,
          );
          assert(!calls.includes("plugin:updater|install"));
          assert.equal(await countdown.isVisible(), false);
          const tryJoin = () =>
            page.evaluate(
              async ({ origin, token }) => {
                const path = "/src/data/application-api.ts";
                const { ApplicationApi } = await import(path);
                const api = ApplicationApi.create(origin, async () => {
                  throw new Error("Unexpected admission");
                });
                return api.enqueueMatchmaking(token, {});
              },
              { origin: runtime.apiOrigin, token },
            );
          assert.deepEqual(await tryJoin(), {
            status: "fail",
            data: { update: "required" },
          });
          assert.equal(sent("/v1/queue").length, 0);
          assert.equal(await page.getByRole("dialog").count(), 1);
          assert(await rejoin.isVisible());
          playing = false;
          inTournament = true;
          const refreshedSession = check("/v1/me/active-session");
          await page.clock.fastForward(4_500);
          await refreshedSession;
          await rejoin.waitFor({ state: "hidden" });
          await page
            .getByText("Weekly tournament", { exact: true })
            .first()
            .waitFor();
          await runIdleCheck(31_000);
          assert(!(await countdown.isVisible()));
          assert(!calls.includes("plugin:updater|install"));
          await tryJoin();
          const tournamentNotice = page.getByRole("dialog", {
            name: "Update required",
          });
          await expect(tournamentNotice).toContainText(
            "You can finish this tournament.",
          );
          await tournamentNotice
            .getByRole("button", { name: "Got it" })
            .click();
          await tournamentNotice.waitFor({ state: "hidden" });
          inTournament = false;
          await runIdleCheck(31_000);
          await countdown.waitFor();
          await expect(countdown.getByRole("timer")).toContainText(
            "10 seconds",
          );
          await page.clock.fastForward(3_000);
          await expect(countdown.getByRole("timer")).toContainText("7 seconds");
          playing = true;
          await runIdleCheck(8_000);
          await countdown.waitFor({ state: "hidden" });
          assert(!calls.includes("plugin:updater|install"));
          playing = false;
          await runIdleCheck(31_000);
          await countdown.waitFor();
          await page.keyboard.press("Escape");
          await countdown.waitFor({ state: "hidden" });
          await page.clock.fastForward(16_000);
          assert(!calls.includes("plugin:updater|install"));
          assert(!(await countdown.isVisible()));
          await runIdleCheck(285_000);
          await countdown.waitFor();
          await countdown.getByRole("button", { name: "Later" }).click();
          await countdown.waitFor({ state: "hidden" });
          await tryJoin();
          const blocked = page.getByRole("dialog", {
            name: "Update required",
          });
          await blocked.waitFor();
          await expect(blocked).toContainText("return to Decks");
          await page.clock.fastForward(20_000);
          assert(await blocked.isVisible());
          assert(!calls.includes("plugin:updater|install"));
          await blocked.getByRole("button", { name: "Got it" }).click();
          await blocked.waitFor({ state: "hidden" });
          await runIdleCheck(6_000);
          await countdown.waitFor();
          // Restart now must use the same last-minute session check.
          playing = true;
          await countdown.getByRole("button", { name: "Restart now" }).click();
          await countdown.waitFor({ state: "hidden" });
          assert(!calls.includes("plugin:updater|install"));
          playing = false;
          await runIdleCheck(31_000);
          await countdown.waitFor();
          await runIdleCheck(11_000);
          await page
            .getByRole("dialog", { name: "Update installed" })
            .waitFor();
          assert.equal(
            calls.filter((name) => name === "plugin:updater|install").length,
            1,
          );
          await expect
            .poll(
              () =>
                calls.filter((name) => name === "plugin:process|restart")
                  .length,
            )
            .toBe(1);
        });
      },
    );
    for (const scenario of ["uninterrupted", "disconnect"] as const) {
      await runtime.runCheck(
        scenario === "disconnect"
          ? "recover a dropped stream, rejoin a match and rejoin between rounds with a pending update"
          : "release during round one, finish three Swiss rounds, then restart from the standings",
        async () => {
          available = false;
          calls.length = 0;
          await verifyTournamentUpdate(
            runtime,
            desktop,
            calls,
            scenario,
            () => {
              available = true;
            },
          );
        },
      );
    }
    runtime.finish();
  },
  "/",
  "desktop",
);
