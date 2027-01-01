/**
 * Standalone Playwright browser E2E qualification for the Matchmaking & Lobby domain.
 *
 * Uses the shared loopback Playwright harness (`playwright-harness.ts`) with
 * in-memory stand-in Auth and Application API room/invitation endpoints.
 *
 * Covers leaving a running draft before admission on desktop and mobile,
 * plus creating a table from Decks, retrying a rejected start and canceling.
 *
 * Usage: node apps/play/scripts/qualify-matchmaking.ts
 */
import { deckDetailSchema } from "@spellwake/application-contracts";
import {
  apiError,
  apiFail,
  apiSuccess,
  assertCondition,
  makeUuid,
  withPlayE2eRuntime,
  type ApiReply,
} from "./playwright-harness.ts";

const SUBJECT = makeUuid(1);
const ACCOUNT = makeUuid(2);
const SESSION_ID = makeUuid(3);
const STANDARD = { id: makeUuid(10), key: "standard", name: "Standard" };
const GOBLINS = makeUuid(40);
const GOBLINS_REV = makeUuid(60);
const CLASSIC_BACK = makeUuid(53);
const CLASSIC_SLEEVE = makeUuid(54);
const IVORY_DICE = makeUuid(55);
const PROFILE = makeUuid(94);
const MIRA = makeUuid(95);
const CONFIG_ID = makeUuid(96);
const HOSTED_ROOM = makeUuid(310);
const FRIEND_ROOM = makeUuid(311);
const FRIEND_INVITE = `${"F".repeat(42)}Q`;
const OWNER_TOKEN = "stand-in-matchmaking-access-token";

const APPEARANCE = {
  backId: CLASSIC_BACK,
  sleeveId: CLASSIC_SLEEVE,
  diceId: IVORY_DICE,
  playmatId: null,
};

const GOBLINS_DETAIL = deckDetailSchema.parse({
  deck: {
    id: GOBLINS,
    name: "Goblins",
    mode: "collection",
    currentRevisionId: GOBLINS_REV,
    format: STANDARD,
    appearance: APPEARANCE,
  },
  revision: {
    id: GOBLINS_REV,
    number: "1",
    entries: Array.from({ length: 15 }, (_, index) => ({
      definitionId: makeUuid(800 + index),
      printingId: makeUuid(900 + index),
      section: "main",
      quantity: "4",
    })),
  },
});

type StandSlot = {
  id: string;
  accountId: string | null;
  seatIndex: string;
  controllerKind: "human" | "ai";
  ready: boolean;
  deckRevisionId: string | null;
};

type StandRoom = {
  id: string;
  hostId: string;
  formatId: string;
  mode: string;
  state: "lobby" | "countdown" | "closed";
  revision: number;
  countdownAt: string | null;
  slots: StandSlot[];
  seats?: number;
};

const standSlot = (n: number, accountId: string | null): StandSlot => ({
  id: makeUuid(n),
  accountId,
  seatIndex: String(n % 10),
  controllerKind: "human",
  ready: false,
  deckRevisionId: null,
});

const roomSummary = (room: StandRoom) => ({
  id: room.id,
  hostId: room.hostId,
  formatId: room.formatId,
  profileId: PROFILE,
  mode: room.mode,
  competitive: false,
  visibility: "private",
  state: room.state,
  revision: String(room.revision),
  structure: "bo1",
  configurationId: CONFIG_ID,
  targetSeatCount: String(room.seats ?? 2),
  countdownAt: room.countdownAt,
});

await withPlayE2eRuntime(
  "matchmaking",
  { authPort: 59985, apiPort: 59986 },
  async (runtime) => {
    const withLobbyScenario = async (
      options: {
        viewport?: { width: number; height: number };
        grantClipboard?: boolean;
        runningDraft?: "host" | "guest" | "swiss";
      },
      fn: (harness: {
        page: Awaited<ReturnType<typeof runtime.browser.newPage>>;
        sent: (path: string) => Record<string, unknown>[];
        rooms: Map<string, StandRoom>;
        invitations: Map<string, string[]>;
      }) => Promise<void>,
    ): Promise<void> => {
      let nextId = 500;
      const rooms = new Map<string, StandRoom>([
        [
          HOSTED_ROOM,
          {
            id: HOSTED_ROOM,
            hostId: ACCOUNT,
            formatId: STANDARD.id,
            mode: "collection",
            state: "lobby",
            revision: 1,
            countdownAt: null,
            slots: [standSlot(320, ACCOUNT)],
          },
        ],
        [
          FRIEND_ROOM,
          {
            id: FRIEND_ROOM,
            hostId: MIRA,
            formatId: STANDARD.id,
            mode: "collection",
            state: "lobby",
            revision: 1,
            countdownAt: null,
            slots: [standSlot(330, MIRA), standSlot(331, null)],
          },
        ],
      ]);
      const invitations = new Map<string, string[]>([
        [FRIEND_ROOM, [FRIEND_INVITE]],
      ]);
      const outcomes = new Map<string, unknown>();

      // Creating a table from Decks now goes through unified events. Invitation
      // links below still exercise the room API.
      const eventId = makeUuid(760);
      const eventPath = `/v1/events/${eventId}`;
      const draft = options.runningDraft;
      let deckRevisionId: string | null = draft ? GOBLINS_REV : null;
      let countdownEndsAt: string | null = null;
      const answer = (
        method: string,
        url: URL,
        body: unknown,
        bearer: string,
      ): ApiReply => {
        if (bearer !== OWNER_TOKEN) {
          return apiFail({ session: "unauthorized" }, 401);
        }
        const path = url.pathname;
        const command = (body ?? {}) as Record<string, unknown>;

        if (method === "GET" && path === "/v1/session") {
          return apiSuccess({
            subjectId: SUBJECT,
            sessionId: SESSION_ID,
            method: "google",
            state: "active",
            accountId: ACCOUNT,
          });
        }
        if (method === "GET" && path === "/v1/account") {
          return apiSuccess({
            accountId: ACCOUNT,
            username: "Planeswalker",
            state: "active",
            appearanceRevision: "1",
            defaults: APPEARANCE,
            wallet: { owned: "0", held: "0", available: "0" },
          });
        }
        if (method === "GET" && path === "/v1/account/profile") {
          return apiSuccess({
            accountId: ACCOUNT,
            cardArtProfile: null,
            supporter: false,
          });
        }
        if (method === "GET" && path === "/v1/account/patreon") {
          return apiSuccess({
            accountId: ACCOUNT,
            linked: false,
            active: false,
            supporter: false,
            tier: null,
          });
        }
        if (method === "GET" && path === "/v1/formats") {
          return apiSuccess({ items: [STANDARD], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/cosmetics") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/purchases") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/decks") {
          return apiSuccess({ items: [GOBLINS_DETAIL.deck], nextCursor: null });
        }
        if (method === "GET" && path === `/v1/decks/${GOBLINS}`) {
          return apiSuccess(GOBLINS_DETAIL);
        }
        if (method === "POST" && path === "/v1/events") {
          return apiSuccess({ eventId });
        }
        if (method === "GET" && path === eventPath) {
          return apiSuccess({
            event: {
              id: eventId,
              title: "Goblins table",
              state: draft ? "running" : "lobby",
              host_account_id: draft === "guest" ? MIRA : ACCOUNT,
              origin: "player",
              play_mode: draft ? "open" : "collection",
              card_source: draft ? "cube_draft" : "constructed",
              tournament_structure: draft === "swiss" ? "swiss" : "single_match",
              format_id: STANDARD.id,
              table_profile_revision_id: PROFILE,
              target_seats: 2,
              filled_seats: 2,
              countdown_ends_at: countdownEndsAt,
            },
            participants: [
              {
                id: makeUuid(761),
                seat_index: 0,
                pod_index: draft ? 0 : null,
                account_id: draft === "guest" ? null : ACCOUNT,
                username: "Host",
                is_self: true,
                deck_revision_id: deckRevisionId,
                is_ready: !!countdownEndsAt,
              },
              {
                id: makeUuid(762),
                seat_index: 1,
                account_id: MIRA,
                username: "Mira",
                deck_revision_id: makeUuid(763),
                is_ready: true,
              },
            ],
            prizeSlots: [],
          });
        }
        if (method === "POST" && path === `${eventPath}/deck`) {
          deckRevisionId = String(command["deckRevisionId"]);
          return apiSuccess({ eventId, deckRevisionId });
        }
        if (method === "POST" && path === `${eventPath}/ready`) {
          const isReady = command["ready"] === true;
          countdownEndsAt = isReady
            ? new Date(Date.now() + 1500).toISOString()
            : null;
          return apiSuccess({ eventId, isReady, countdownEndsAt });
        }
        if (method === "POST" && path === `${eventPath}/start`) {
          return apiFail({ event: "A selected deck couldn't be admitted to this table." }, 409);
        }
        if (method === "GET" && path === "/v1/me/active-session") {
          return apiSuccess({ activeMatch: null, activeSyncEvent: null });
        }
        if (method === "POST" && path === `${eventPath}/drop`) {
          return apiSuccess({ eventId, dropped: true });
        }
        if (method === "POST" && path === `${eventPath}/cancel`) {
          return apiSuccess({ eventId });
        }
        if (method === "GET" && path === "/v1/table-profiles") {
          return apiSuccess({
            accountId: ACCOUNT,
            items: [
              {
                id: PROFILE,
                key: "free_for_all",
                minimumSeats: "2",
                seatCapacity: "4",
                hasMatchmaking: false,
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === `/v1/players/${MIRA}/profile`) {
          return apiSuccess({
            viewerAccountId: ACCOUNT,
            person: { id: MIRA, username: "Mira", isDeleted: false },
            cardArtProfile: null,
            supporter: false,
          });
        }
        if (method === "POST" && path === "/v1/rooms/commands/disposition") {
          const inner = (command["command"] ?? {}) as { requestId?: string };
          const known = outcomes.get(inner.requestId ?? "");
          return apiSuccess(
            known === undefined
              ? { state: "unknown", response: null }
              : (known as { status: string }).status === "success"
                ? { state: "accepted", response: known }
                : { state: "rejected", response: known },
          );
        }
        if (method === "POST" && path === "/v1/rooms/commands") {
          const kind = command["kind"];
          const inner = (command["command"] ?? {}) as Record<
            string,
            string | null
          >;
          const keep = (reply: ApiReply): ApiReply => {
            outcomes.set(String(inner["requestId"] ?? ""), reply.body);
            return reply;
          };
          if (kind === "create") {
            const room: StandRoom = {
              id: makeUuid(nextId++),
              hostId: ACCOUNT,
              formatId: String(inner["formatId"] ?? STANDARD.id),
              mode: String(inner["mode"] ?? "collection"),
              state: "lobby",
              revision: 1,
              countdownAt: null,
              slots: [
                {
                  id: makeUuid(300),
                  accountId: ACCOUNT,
                  seatIndex: "0",
                  controllerKind: "human",
                  ready: false,
                  deckRevisionId: null,
                },
                {
                  id: makeUuid(301),
                  accountId: MIRA,
                  seatIndex: "1",
                  controllerKind: "human",
                  ready: false,
                  deckRevisionId: null,
                },
              ],
            };
            rooms.set(room.id, room);
            return keep(apiSuccess({ resourceId: room.id }));
          }
          const room = rooms.get(String(inner["roomId"] ?? ""));
          if (!room) return keep(apiFail({ room: "unavailable" }));
          if (inner["expectedRevision"] !== String(room.revision)) {
            return keep(apiFail({ revision: "conflict" }));
          }
          room.revision += 1;
          if (kind === "select_deck") {
            const own = room.slots.find((s) => s.accountId === ACCOUNT);
            if (own) own.deckRevisionId = inner["deckRevisionId"] ?? null;
          } else {
            room.state = "closed";
          }
          return keep(apiSuccess({ resourceId: room.id }));
        }

        const roomPath =
          /^\/v1\/rooms\/([^/]+)(?:\/(ready|unready|configuration|invitations|join))?$/.exec(
            path,
          );
        if (roomPath) {
          const room = rooms.get(roomPath[1] ?? "");
          if (!room) return apiFail({ room: "unavailable" }, 404);
          const action = roomPath[2];
          if (method === "POST" && action === "invitations") {
            if (room.hostId !== ACCOUNT) {
              return apiFail({ room: "unavailable" });
            }
            if (command["expectedRevision"] !== String(room.revision)) {
              return apiFail({ revision: "conflict" });
            }
            const token = `${String(nextId++).padStart(42, "I")}A`;
            invitations.set(room.id, [
              ...(invitations.get(room.id) ?? []),
              token,
            ]);
            return apiSuccess({ resourceId: makeUuid(nextId++), token });
          }
          if (method === "POST" && action === "join") {
            const mine = room.slots.find((s) => s.accountId === ACCOUNT);
            if (mine) {
              return apiSuccess({ resourceId: room.id, slotId: mine.id });
            }
            if (
              !invitations
                .get(room.id)
                ?.includes(String(command["token"] ?? ""))
            ) {
              return apiFail({ invitation: "unavailable" });
            }
            const open = room.slots.find((s) => s.accountId === null);
            if (!open) return apiFail({ capacity: "full" });
            open.accountId = ACCOUNT;
            room.revision += 1;
            return apiSuccess({ resourceId: room.id, slotId: open.id });
          }
          if (!room.slots.some((s) => s.accountId === ACCOUNT)) {
            return apiFail({ room: "unavailable" }, 404);
          }
          if (method === "GET" && !action) {
            return apiSuccess({
              accountId: ACCOUNT,
              room: roomSummary(room),
              slots: {
                items: room.slots.map((slot) => ({
                  ...slot,
                  deckRevisionId:
                    slot.accountId === ACCOUNT ? slot.deckRevisionId : null,
                })),
                nextCursor: null,
              },
            });
          }
          if (method === "GET" && action === "configuration") {
            return apiSuccess({
              accountId: ACCOUNT,
              roomId: room.id,
              revision: String(room.revision),
              profileId: PROFILE,
              structure: "bo1",
              teams: [],
            });
          }
          if (
            method === "POST" &&
            (action === "ready" || action === "unready")
          ) {
            if (command["expectedRevision"] !== String(room.revision)) {
              return apiFail({ revision: "conflict" });
            }
            room.revision += 1;
            const ready = action === "ready";
            for (const slot of room.slots) slot.ready = ready;
            room.state = ready ? "countdown" : "lobby";
            room.countdownAt = ready
              ? new Date(Date.now() + 60_000).toISOString()
              : null;
            const reply = apiSuccess({
              resourceId: room.id,
              revision: String(room.revision),
            });
            outcomes.set(String(command["requestId"] ?? ""), reply.body);
            return reply;
          }
        }
        return apiError("No such route.", 404);
      };

      await runtime.withAuthedPage(
        {
          token: OWNER_TOKEN,
          subject: SUBJECT,
          viewport: options.viewport,
          answer,
          extraRoutes: async (context) => {
            if (options.grantClipboard) {
              await context.grantPermissions([
                "clipboard-read",
                "clipboard-write",
              ]);
            }
          },
        },
        async ({ page, sent }) => {
          await fn({ page, sent, rooms, invitations });
        },
      );
    };

    await runtime.runCheck("A running Swiss draft opens the tournament hub", async () => {
      await withLobbyScenario({ runningDraft: "swiss" }, async ({ page }) => {
        const path = `/events/${makeUuid(760)}`;
        await page.goto(`${runtime.origin}${path}`);
        await page.waitForURL(`**${path}/hub`);
      });
    });

    for (const role of ["host", "guest"] as const) {
      await runtime.runCheck(`Running cube draft lets the ${role} drop before admission`, async () => {
        await withLobbyScenario({
          runningDraft: role,
          viewport: role === "guest" ? { width: 390, height: 844 } : { width: 1440, height: 900 },
        }, async ({ page, sent }) => {
          const eventId = makeUuid(760);
          const path = `/v1/events/${eventId}`;
          await page.goto(`${runtime.origin}/events/${eventId}`);
          const drop = page.getByRole("button", { name: /^Drop( from event)?$/ });
          await drop.waitFor();
          assertCondition(await page.getByText(/Draft starting|Preparing pack 1/).count() === 0,
            "Completed drafts must not return to pack preparation");
          await page.getByText("Preparing table", { exact: true }).first().waitFor();
          if (role === "host") {
            await page.getByRole("button", { name: "Resume start" }).click();
            await page.getByRole("button", { name: "Drop from event" }).waitFor();
          }
          await drop.click();
          await page.getByRole("dialog").getByRole("button", { name: "Drop from event" }).click();
          await page.waitForURL(/\/open-play\/tables$/);
          assertCondition(sent(`${path}/drop`).length === 1 && !sent(`${path}/cancel`).length &&
            !sent(`${path}/leave`).length, "A running seat must use Drop exactly once");
        });
      });
    }

    await runtime.runCheck(
      "Create table selects the deck, Ready starts the countdown, and Cancel closes the event",
      async () => {
        await withLobbyScenario({}, async ({ page, sent }) => {
          await page.goto(`${runtime.origin}/collection/decks`);
          await page.getByRole("button", { name: "Play Goblins" }).click();
          await page
            .getByRole("dialog", { name: "Play Goblins" })
            .getByRole("button", { name: "Create table", exact: true })
            .click();
          const [detail] = await Promise.all([
            page.waitForResponse((response) =>
              response.request().method() === "GET" &&
              response.url() === `${runtime.apiOrigin}/v1/decks/${GOBLINS}`),
            page
              .getByRole("dialog", { name: "Create table", exact: true })
              .getByRole("button", { name: "Create table", exact: true })
              .click(),
          ]);
          assertCondition(detail.ok(), "Expected the lobby to load the saved Goblins revision");
          const path = `/v1/events/${makeUuid(760)}`;
          await page.waitForURL(`**/events/${makeUuid(760)}`);
          await page.getByText("Mira", { exact: true }).first().waitFor();
          await page.getByRole("button", { name: "Ready", exact: true }).click();
          const issue = page.getByText(/selected deck couldn.t be admitted/i);
          await issue.waitFor({ timeout: 8000 });
          // A toast remains visible after the failed vote has been released.
          await issue.waitFor({ state: "hidden", timeout: 10000 });
          await page
            .getByRole("button", { name: "Ready", exact: true })
            .click();
          await page
            .getByText(/^Starting in \d+/)
            .first()
            .waitFor();
          await issue.waitFor({ timeout: 8000 });
          assertCondition(sent(`${path}/start`).length === 2,
            "Each fresh countdown should start once after a rejected launch");
          const createdEvent = sent("/v1/events")[0];
          const createdParams =
            createdEvent &&
            typeof createdEvent["params"] === "object" &&
            createdEvent["params"] !== null
              ? (createdEvent["params"] as Record<string, unknown>)
              : createdEvent;
          assertCondition(
            createdParams?.["formatId"] === STANDARD.id,
            "Expected Standard event",
          );
          assertCondition(
            sent(`${path}/deck`)[0]?.["deckRevisionId"] === GOBLINS_REV,
            "Expected auto-selected Goblins deck revision",
          );
          assertCondition(
            sent(`${path}/ready`)[0]?.["ready"] === true,
            "Expected ready command",
          );

          await page
            .getByRole("button", { name: "Cancel", exact: true })
            .click();
          await page
            .getByRole("button", { name: "Cancel table", exact: true })
            .click();
          await page.waitForURL(/\/collection\/tables$/);
          assertCondition(
            sent(`${path}/cancel`).length === 1,
            "Expected one host cancellation",
          );
        });
      },
    );

    runtime.finish();
  },
);
