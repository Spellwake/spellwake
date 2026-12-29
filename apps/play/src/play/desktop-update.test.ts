import { expect, test } from "bun:test";
import { ApplicationApi } from "../data/application-api";
import { friendlyFailMessage } from "../lib/friendly-errors";
import { DesktopUpdater, type DesktopPackage } from "./desktop-update";
import {
  admissionBlock,
  hasPendingWrite,
  isNewAdmission,
  playVersion,
  trackWebRelease,
  trackWrite,
} from "./match-admission";
import { playerIsIdle, updateDestination } from "./update-safety";

test("admission sends the release version and handles a server refusal without retrying", async () => {
  const versions: Array<string | null> = [];
  const api = ApplicationApi.create("https://app.example", async (_, init) => {
    versions.push(new Headers(init?.headers).get("x-spellwake-version"));
    return Response.json(
      { status: "fail", data: { update: "required" } },
      { status: 409 },
    );
  })!;
  expect(playVersion).toMatch(/^\d+\.\d+\.\d+$/);
  expect(await api.enqueueMatchmaking("token", {})).toEqual({
    status: "fail",
    data: { update: "required" },
  });
  await api.queueState("token");
  expect(versions).toEqual([playVersion, null]);
  expect(friendlyFailMessage({ update: "required" }, "Try again.")).toBe(
    "Update Spellwake before joining a new table.",
  );
});

test("a reloaded tab already running the staged entry can join while another tab is open", async () => {
  const sent: string[] = [];
  const api = ApplicationApi.create("https://app.example", async (_, init) => {
    sent.push(new Headers(init?.headers).get("x-spellwake-version")!);
    return Response.json({ status: "fail", data: { queue: "closed" } });
  })!;
  const entry = "/assets/app-current.js";
  const web = {
    active: {},
    waiting: {
      postMessage(message: { entry: string }, [port]: MessagePort[]) {
        port!.postMessage(message.entry === entry);
        port!.close();
      },
    },
  } as unknown as ServiceWorkerRegistration;
  try {
    trackWebRelease(web, "/assets/app-older.js");
    await api.enqueueMatchmaking("token", {});
    expect(sent).toEqual([]);
    trackWebRelease(web, entry);
    await api.enqueueMatchmaking("token", {});
    expect(sent).toEqual([playVersion]);
  } finally {
    trackWebRelease(undefined);
  }
});

const tournament = {
  eventId: crypto.randomUUID(),
  title: "Table",
  state: "lobby",
  playMode: "open",
  cardSource: "booster_draft",
  tournamentStructure: "swiss",
  currentRound: 0,
  totalRounds: 3,
  isHost: false,
  hostIsSpectator: false,
  participantId: crypto.randomUUID(),
  seatIndex: 0,
};

test("a waiting release preserves only the player's existing tournament", async () => {
  const { eventId } = tournament;
  let activeSyncEvent: unknown = tournament;
  const writes: string[] = [];
  const api = ApplicationApi.create(
    "https://app.example",
    async (url, init) => {
      const path = new URL(String(url)).pathname;
      if (path === "/v1/me/active-session")
        return Response.json({
          status: "success",
          data: { activeMatch: null, activeSyncEvent },
        });
      writes.push(path);
      expect(new Headers(init?.headers).get("x-spellwake-version")).toBe(
        playVersion,
      );
      return Response.json({
        status: "success",
        data: {
          eventId,
          countdownEndsAt: null,
          ...(path.endsWith("/ready") ? { isReady: true } : {}),
        },
      });
    },
  )!;
  const blocked = { status: "fail", data: { update: "required" } } as const;
  trackWebRelease({ active: {}, waiting: {} } as ServiceWorkerRegistration);
  try {
    expect((await api.setEventReady("token", eventId, true)).status).toBe(
      "success",
    );
    activeSyncEvent = {
      ...tournament,
      isHost: true,
      hostIsSpectator: true,
      participantId: null,
      seatIndex: null,
    };
    expect((await api.startEventLobby("token", eventId)).status).toBe(
      "success",
    );
    expect(await api.joinEventLobby("token", eventId)).toEqual(blocked);
    expect(await api.enqueueMatchmaking("token", {})).toEqual(blocked);
    expect(await api.startEventLobby("token", crypto.randomUUID())).toEqual(
      blocked,
    );
    for (activeSyncEvent of [
      null,
      {},
      { ...tournament, participantId: null },
      { ...tournament, state: "completed" },
      { ...tournament, tournamentStructure: "single_match" },
    ]) {
      expect(await api.setEventReady("token", eventId, true)).toEqual(blocked);
    }
    expect(writes).toEqual(
      ["ready", "start"].map(
        (action) => `/v1/events/${eventId}/${action}`,
      ),
    );
  } finally {
    trackWebRelease(undefined);
  }
});

function fixture(overrides: Partial<DesktopPackage> = {}) {
  const calls: string[] = [];
  const updater = new DesktopUpdater(
    async () => {
      calls.push("check");
      return {
        download: async () => {
          calls.push("download");
        },
        install: async () => {
          calls.push("install");
        },
        close: async () => {
          calls.push("close");
        },
        ...overrides,
      };
    },
    async () => {
      calls.push("restart");
    },
  );
  return { calls, updater };
}

test("concurrent checks start one background download and decline new matches immediately", async () => {
  let finish!: () => void;
  const download = new Promise<void>((resolve) => {
    finish = resolve;
  });
  const { updater, calls } = fixture({ download: () => download });
  const [, , reason] = await Promise.all([
    updater.refresh(),
    updater.refresh(),
    admissionBlock(updater),
  ]);
  expect(reason).toBe("downloading");
  expect(updater.snapshot()).toBe("downloading");
  await updater.installWhenSafe(
    async () => true,
    () => true,
  );
  expect(calls).toEqual(["check"]);
  finish();
  await download;
  expect(updater.snapshot()).toBe("ready");
  expect(await admissionBlock(updater)).toBe("ready");
  expect(calls).toEqual(["check"]);
});

test("uncertain, busy, aborted and stale idle decisions never activate, then install only once", async () => {
  const { updater, calls } = fixture();
  await updater.refresh();
  let idle = true;
  const safe = () => idle && !hasPendingWrite();
  await updater.installWhenSafe(async () => false, safe);
  await updater.installWhenSafe(async () => {
    throw new Error("offline");
  }, safe);
  await updater.installWhenSafe(async () => {
    idle = false;
    return true;
  }, safe);
  idle = true;
  const done = trackWrite();
  await updater.installWhenSafe(async () => true, safe);
  done();
  expect(calls).toEqual(["check", "download"]);
  await Promise.all(
    [1, 2].map(() => updater.installWhenSafe(async () => true, safe)),
  );
  await updater.refresh(true);
  expect(calls).toEqual(["check", "download", "install", "close", "restart"]);
  expect(await admissionBlock(updater)).toBe("restart");
});

test("a failed check blocks only new play, a verified current build can join", async () => {
  let offline = true;
  const updater = new DesktopUpdater(
    async () => {
      if (offline) throw new Error("offline");
      return null;
    },
    async () => {},
  );
  expect(await admissionBlock(updater)).toBe("unavailable");
  offline = false;
  expect(await admissionBlock(updater)).toBeNull();
  expect(
    await admissionBlock(null, {
      active: {},
      waiting: {},
    } as ServiceWorkerRegistration),
  ).toBe("web-required");
  expect(
    await admissionBlock(null, {
      active: null,
      waiting: {},
    } as ServiceWorkerRegistration),
  ).toBeNull();
});

test("an interrupted or invalid package remains required even on a stale feed response", async () => {
  let attempts = 0;
  const updater = new DesktopUpdater(
    async () =>
      ++attempts === 1
        ? {
            download: async () => {
              throw new Error("signature");
            },
            close: async () => {},
            install: async () => {
              throw new Error("unexpected");
            },
          }
        : null,
    async () => {},
  );
  await updater.refresh();
  expect(await admissionBlock(updater)).toBe("download-failed");
  expect(updater.snapshot()).toBe("download-failed");
});

test("failed installation releases resources and never loops or relaunches", async () => {
  const { updater, calls } = fixture({
    install: async () => {
      throw new Error("denied");
    },
  });
  await updater.refresh();
  for (let i = 0; i < 2; i++)
    await updater.installWhenSafe(
      async () => true,
      () => true,
    );
  expect(calls).toEqual(["check", "download", "close"]);
  expect(updater.snapshot()).toBe("install-failed");
});

test("new matchmaking is distinct from resuming, leaving and finishing a seat", () => {
  for (const path of [
    "queue",
    "events",
    "events/a/join",
    "events/a/start",
    "events/limited/a/enroll",
    "events/swiss/a/register",
    "events/a/ready",
  ]) {
    expect(
      isNewAdmission("POST", "/v1/" + path, { kind: "create", ready: true }),
    ).toBe(true);
    expect(isNewAdmission("GET", "/v1/" + path, undefined)).toBe(false);
  }
  for (const path of [
    "queue/a/cancel",
    "rooms/a/ready",
    "events/a/ready",
    "events/a/leave",
    "games/a/commands",
    "games/a/reconnect",
    "events/a/between-rounds",
  ])
    expect(
      isNewAdmission("POST", "/v1/" + path, {
        kind: "leave",
        ready: false,
        cancel: true,
      }),
    ).toBe(false);
  for (const path of [
    "/open-play/decks",
    "/collection/tables",
    "/league/events",
  ])
    expect(updateDestination(path)).toBe(true);
  for (const path of [
    "/matches/a",
    "/events/a",
    "/trades",
    "/collection/decks/a",
    "/",
  ])
    expect(updateDestination(path)).toBe(false);
});

test("check every queue page and the current authenticated session, fail closed on unexpected data", async () => {
  const accountId = crypto.randomUUID();
  const id = crypto.randomUUID();
  const ticket = {
    id,
    state: "canceled",
    intentId: null,
    deckRevisionId: crypto.randomUUID(),
    mode: "open",
    competitive: false,
    alternativeIndex: null,
    formatId: null,
    claimedRoomId: null,
    reservedMatchId: null,
  };
  const run = async (items: unknown[], session: unknown, owner = accountId) => {
    const api = ApplicationApi.create("https://app.example", async (url) => {
      const address = new URL(String(url));
      const data =
        address.pathname === "/v1/me/active-session"
          ? session
          : address.searchParams.get("after") === id
            ? { accountId: owner, items, nextCursor: null }
            : { accountId, items: [ticket], nextCursor: id };
      return Response.json({ status: "success", data });
    })!;
    return playerIsIdle(api, "token", accountId, new AbortController().signal);
  };
  const free = { activeMatch: null, activeSyncEvent: null };
  expect(await run([], free)).toBe(true);
  expect(await run([], free, crypto.randomUUID())).toBe(false);
  expect(await run([{}], free)).toBe(false);
  expect(await run([{ ...ticket, state: "queued" }], free)).toBe(false);
  expect(
    await run(
      [{ ...ticket, state: "claimed", claimedRoomId: crypto.randomUUID() }],
      free,
    ),
  ).toBe(false);
  expect(await run([], {})).toBe(false);
  expect(
    await run([], {
      ...free,
      activeMatch: {
        matchId: id,
        state: "playing",
        mode: "open",
        structure: "bo3",
        eventId: null,
        eventPairingId: null,
      },
    }),
  ).toBe(false);
  for (const state of ["lobby", "drafting", "deckbuilding", "running"])
    expect(
      await run([], {
        ...free,
        activeSyncEvent: { ...tournament, state },
      }),
    ).toBe(false);
});
