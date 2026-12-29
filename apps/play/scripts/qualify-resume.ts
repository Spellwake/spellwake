import assert from "node:assert/strict";
import {
  apiError,
  apiSuccess,
  makeUuid,
  withPlayE2eRuntime,
} from "./playwright-harness.ts";

// Exercise the actual account gate, active-session read and router on the web root.
// Only the account and table service are simulated. Never contact a real game.
export async function verifyInstalledResume() {
  const accountId = makeUuid(1);
  const subjectId = makeUuid(2);
  const matchId = makeUuid(3);
  const eventId = makeUuid(4);
  const writes: string[] = [];
  let state = "active";
  let interruptNextRead = false;
  await withPlayE2eRuntime(
    "installed-resume",
    { authPort: 59983, apiPort: 59984 },
    async (runtime) => {
      await runtime.withAuthedPage(
        {
          subject: subjectId,
          token: "stand-in-player",
          viewport: { width: 390, height: 844 },
          extraRoutes: async (context) => {
            await context.route("https://**", (route) => route.abort());
            await context.addInitScript(() =>
              Object.defineProperty(navigator, "standalone", { value: true }),
            );
          },
          answer(method, url) {
            if (method !== "GET") writes.push(url.pathname);
            switch (url.pathname) {
              case "/v1/session":
                return apiSuccess({
                  subjectId,
                  sessionId: makeUuid(5),
                  method: "google",
                  state: "active",
                  accountId,
                });
              case "/v1/onboarding":
                return apiSuccess({
                  completed: true,
                  starterDeckClaim: null,
                  howHeard: null,
                  howHeardDetail: null,
                });
              case "/v1/me/system-announcements":
                return apiSuccess({ accountId, items: [], olderIds: [] });
              case "/v1/me/active-session":
                if (interruptNextRead) {
                  interruptNextRead = false;
                  return apiError("Temporary disconnect", 503);
                }
                return apiSuccess({
                  activeMatch:
                    state === "ended"
                      ? null
                      : {
                          matchId,
                          state,
                          structure: "bo1",
                          mode: "open",
                          eventId,
                          eventPairingId: null,
                        },
                  activeSyncEvent: null,
                });
              default:
                return apiError("Outside the launch flow", 404);
            }
          },
        },
        async ({ page }) => {
          const home = runtime.origin + "/";
          const key = "spellwake.last-table.v1";
          const save = (owner: string, table: string) =>
            page.evaluate(
              ({ accountId, matchId, key }) =>
                localStorage.setItem(
                  key,
                  JSON.stringify({ accountId, matchId }),
                ),
              { accountId: owner, matchId: table, key },
            );
          await page.goto(home, { waitUntil: "domcontentloaded" });
          const prompt = page.getByRole("dialog", {
            name: "Rejoin active match",
          });
          await prompt.waitFor();
          for (const [owner, table] of [
            [makeUuid(9), matchId],
            [accountId, makeUuid(10)],
          ] as const) {
            await save(owner, table);
            await page.goto(home);
            await prompt.waitFor();
            assert.equal(new URL(page.url()).pathname, "/collection/decks");
          }
          await save(accountId, matchId);
          await page.goto(home + "open-play/decks");
          await prompt.waitFor();
          assert.equal(new URL(page.url()).pathname, "/open-play/decks");
          state = "ready";
          await page.goto(home);
          await prompt.waitFor();
          state = "active";
          // A brief network loss after signing in must not strand the player in the lobby.
          interruptNextRead = true;
          await page.goto(home);
          await page.waitForURL(
            home + "match?match=" + matchId + "&event=" + eventId,
          );
          assert.equal(interruptNextRead, false);
          assert.equal(
            await page.evaluate((key) => localStorage.getItem(key), key),
            JSON.stringify({ accountId, matchId }),
          );
          state = "ended";
          await page.goto(home);
          await page.waitForURL(home + "collection/decks");
          assert.equal(
            await page.evaluate((key) => localStorage.getItem(key), key),
            null,
          );
          assert.deepEqual(
            writes.filter((path) => /match|game|decision/.test(path)),
            [],
          );
          // A waiting worker blocks a fresh seat without interrupting recovery.
          const result = await page.evaluate(async (origin) => {
            const admission = "/src/play/match-admission.ts";
            const api = "/src/data/application-api.ts";
            (await import(admission)).trackWebRelease({
              active: {},
              waiting: {},
            });
            return (await import(api)).ApplicationApi.create(
              origin,
            ).enqueueMatchmaking("stand-in-player", {});
          }, runtime.apiOrigin);
          assert.deepEqual(result, {
            status: "fail",
            data: { update: "required" },
          });
          const update = page.getByRole("dialog", { name: "Update required" });
          await update.waitFor();
          await update
            .getByText(
              "Save your changes, then reload this tab to update Spellwake. If the update is still pending, close all Spellwake tabs and reopen the app.",
              { exact: true },
            )
            .waitFor();
          assert.equal(
            await update.getAttribute("data-presentation"),
            "dialog",
          );
          assert.equal(writes.includes("/v1/queue"), false);
          await update.getByRole("button", { name: "Reload tab" }).waitFor();
          await update.getByRole("button", { name: "Later" }).click();
          await update.waitFor({ state: "hidden" });
          assert.equal(new URL(page.url()).pathname, "/collection/decks");
        },
      );
    },
    "/",
  );
  console.log(
    "Installed launch, interrupted table read, seat ownership, shortcuts and completed matches passed",
  );
}
