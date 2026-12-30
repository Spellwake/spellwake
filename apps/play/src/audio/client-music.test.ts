import { describe, expect, test } from "bun:test";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import {
  CLIENT_MUSIC_URLS,
  createClientMusicEngine,
  deriveMatchMusicIntensity,
  musicOutputGain,
  resolveClientMusicSelection,
} from "./client-music";
import {
  getMatchMusicIntensity,
  notifyMusicDuck,
  setMatchMusicIntensity,
  subscribeMusicDuck,
} from "./audio-ducking";

function fakeSnapshot(opts: {
  lives: number[];
  turnNumber?: number;
  battlefieldCount?: number;
  attackers?: number;
}): PlayerSnapshot {
  const players = opts.lives.map((life, i) => ({
    seatId: `p${i + 1}`,
    life: String(life),
  }));
  const zones = [{ handle: "z-bf", zoneType: "battlefield" }];
  const visibleObjects = Array.from({ length: opts.battlefieldCount ?? 0 }, (_, i) => ({
    handle: `obj-${i}`,
    zone: "z-bf",
  }));
  const attackers = Array.from({ length: opts.attackers ?? 0 }, (_, i) => ({
    attacker: `atk-${i}`,
    defender: { seat: "p2" },
  }));
  return {
    players,
    zones,
    visibleObjects,
    turn: { number: String(opts.turnNumber ?? 3), activeSeatIds: ["p1"] },
    combat: attackers.length > 0 ? { attackers, blockers: [] } : undefined,
  } as unknown as PlayerSnapshot;
}

type Deferred = { resolve: () => void; reject: (err?: unknown) => void };

/** Minimal deterministic fake browser audio harness for testing crossfade races and ducking. */
function withFakeBrowserAudio(run: (env: {
  audios: Array<{
    src: string;
    paused: boolean;
    currentTime: number;
    duration: number;
    volume: number;
    playCalls: number;
    pending: Deferred[];
    resolveLastPlay: () => void;
    rejectLastPlay: (err?: unknown) => void;
  }>;
  triggerGesture: () => void;
  setHidden: (hidden: boolean) => void;
  flushMicrotasks: () => Promise<void>;
}) => Promise<void>): Promise<void> {
  const g = globalThis as Record<string, unknown>;
  const prevWindow = g.window;
  const prevDocument = g.document;
  const prevAudio = g.Audio;
  const prevAudioCtx = g.AudioContext;

  const winListeners = new Map<string, Set<() => void>>();
  const docListeners = new Map<string, Set<() => void>>();
  let isHidden = false;

  const audios: Array<{
    src: string;
    paused: boolean;
    currentTime: number;
    duration: number;
    volume: number;
    playCalls: number;
    pending: Deferred[];
    resolveLastPlay: () => void;
    rejectLastPlay: (err?: unknown) => void;
  }> = [];

  class FakeAudio {
    private _src = "";
    loop = false;
    preload = "";
    crossOrigin: string | null = null;
    paused = true;
    currentTime = 0;
    duration = 130;
    volume = 1;
    playCalls = 0;
    pending: Deferred[] = [];
    private listeners = new Map<string, Set<() => void>>();

    constructor() {
      audios.push(this);
    }
    get src() {
      return this._src;
    }
    set src(v: string) {
      this._src = new URL(v, "http://127.0.0.1:6204/").href;
      // Real HTMLMediaElement aborts all pending play() promises on src change.
      const old = this.pending;
      this.pending = [];
      queueMicrotask(() => old.forEach((p) => p.reject(new Error("AbortError"))));
    }
    addEventListener(type: string, cb: () => void) {
      if (!this.listeners.has(type)) this.listeners.set(type, new Set());
      this.listeners.get(type)!.add(cb);
    }
    removeAttribute(attr: string) {
      if (attr === "src") this._src = "";
    }
    load() {}
    pause() {
      this.paused = true;
      // Real HTMLMediaElement aborts all pending play() promises on pause().
      const old = this.pending;
      this.pending = [];
      queueMicrotask(() => old.forEach((p) => p.reject(new Error("AbortError"))));
    }
    play(): Promise<void> {
      this.playCalls++;
      this.paused = false;
      return new Promise<void>((resolve, reject) => {
        this.pending.push({ resolve, reject });
      });
    }
    resolveLastPlay() {
      // Real HTMLMediaElement resolves ALL pending play() promises together on "notify about playing".
      const all = this.pending;
      this.pending = [];
      all.forEach((d) => d.resolve());
    }
    rejectLastPlay(err: unknown = new Error("AbortError")) {
      const all = this.pending;
      this.pending = [];
      all.forEach((d) => d.reject(err));
    }
  }

  g.window = {
    location: { href: "http://127.0.0.1:6204/" },
    addEventListener: (type: string, cb: () => void) => {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type)!.add(cb);
    },
    removeEventListener: (type: string, cb: () => void) => {
      winListeners.get(type)?.delete(cb);
    },
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
  };
  g.document = {
    get hidden() {
      return isHidden;
    },
    addEventListener: (type: string, cb: () => void) => {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type)!.add(cb);
    },
    removeEventListener: (type: string, cb: () => void) => {
      docListeners.get(type)?.delete(cb);
    },
  };
  g.Audio = FakeAudio;
  // Omit AudioContext so direct volume assertions observe exact target gains immediately.
  delete g.AudioContext;

  const env = {
    audios,
    triggerGesture() {
      for (const cb of winListeners.get("pointerdown") ?? []) cb();
    },
    setHidden(hidden: boolean) {
      isHidden = hidden;
      for (const cb of docListeners.get("visibilitychange") ?? []) cb();
    },
    async flushMicrotasks() {
      for (let i = 0; i < 6; i++) await Promise.resolve();
    },
  };

  return run(env).finally(() => {
    if (prevWindow === undefined) delete g.window;
    else g.window = prevWindow;
    if (prevDocument === undefined) delete g.document;
    else g.document = prevDocument;
    if (prevAudio === undefined) delete g.Audio;
    else g.Audio = prevAudio;
    if (prevAudioCtx === undefined) delete g.AudioContext;
    else g.AudioContext = prevAudioCtx;
  });
}

describe("resolveClientMusicSelection", () => {
  test("maps every client tier to its cohesive soundtrack bed", () => {
    expect(
      resolveClientMusicSelection({
        pathname: "/collection/decks",
        isEntering: false,
        isRestricted: false,
        matchIntensity: null,
      }).track,
    ).toBe("browsing");

    expect(
      resolveClientMusicSelection({
        pathname: "/open-play/tables",
        isEntering: false,
        isRestricted: false,
        matchIntensity: null,
      }).track,
    ).toBe("lobby");

    // Spectate list stays in lobby music; spectating a live match enters match music.
    expect(
      resolveClientMusicSelection({
        pathname: "/spectate",
        isEntering: false,
        isRestricted: false,
        matchIntensity: null,
      }).track,
    ).toBe("lobby");

    expect(
      resolveClientMusicSelection({
        pathname: "/spectate/match-42",
        isEntering: false,
        isRestricted: false,
        matchIntensity: "standard",
      }).track,
    ).toBe("match-standard");

    expect(
      resolveClientMusicSelection({
        pathname: "/events/evt-1/draft",
        isEntering: false,
        isRestricted: false,
        matchIntensity: null,
      }).track,
    ).toBe("lobby");

    expect(
      resolveClientMusicSelection({
        pathname: "/match/game-1",
        isEntering: false,
        isRestricted: false,
        matchIntensity: "standard",
      }).track,
    ).toBe("match-standard");

    expect(
      resolveClientMusicSelection({
        pathname: "/match/game-1",
        isEntering: false,
        isRestricted: false,
        matchIntensity: "calm",
      }).track,
    ).toBe("lobby");

    expect(
      resolveClientMusicSelection({
        pathname: "/match/game-1",
        isEntering: false,
        isRestricted: false,
        matchIntensity: "escalation",
      }).track,
    ).toBe("match-escalation");
  });

  test("stays silent on standalone, entry, restricted, and legal routes without music controls", () => {
    for (const pathname of ["/auth/callback", "/privacy", "/terms", "/agreement", "/crucible"]) {
      expect(
        resolveClientMusicSelection({
          pathname,
          isEntering: false,
          isRestricted: false,
          matchIntensity: null,
        }).track,
      ).toBeNull();
    }
    expect(
      resolveClientMusicSelection({
        pathname: "/crucible",
        isEntering: true,
        isRestricted: false,
        matchIntensity: null,
      }).track,
    ).toBeNull();
    expect(
      resolveClientMusicSelection({
        pathname: "/sign-in",
        isEntering: true,
        isRestricted: false,
        matchIntensity: null,
      }).track,
    ).toBeNull();
    expect(
      resolveClientMusicSelection({
        pathname: "/collection/decks",
        isEntering: false,
        isRestricted: true,
        matchIntensity: null,
      }).track,
    ).toBeNull();
  });
});

describe("deriveMatchMusicIntensity", () => {
  test("uses standard for early 1v1 and escalates at low life, lethal damage, or big combat waves", () => {
    expect(deriveMatchMusicIntensity(fakeSnapshot({ lives: [20, 20], turnNumber: 3 }))).toBe(
      "standard",
    );
    expect(deriveMatchMusicIntensity(fakeSnapshot({ lives: [20, 7], turnNumber: 5 }))).toBe(
      "escalation",
    );
    // Lethal damage (0 life) keeps escalation active rather than dropping back to standard.
    expect(deriveMatchMusicIntensity(fakeSnapshot({ lives: [18, 0], turnNumber: 5 }))).toBe(
      "escalation",
    );
    expect(
      deriveMatchMusicIntensity(fakeSnapshot({ lives: [18, 16], turnNumber: 5, attackers: 4 })),
    ).toBe("escalation");
  });

  test("uses calm Velvet Table bed for opening Commander/multiplayer turns and escalates at <= 16 life", () => {
    expect(
      deriveMatchMusicIntensity(fakeSnapshot({ lives: [40, 40, 38, 39], turnNumber: 3 })),
    ).toBe("calm");
    expect(
      deriveMatchMusicIntensity(fakeSnapshot({ lives: [40, 35, 15, 29], turnNumber: 6 })),
    ).toBe("escalation");
  });

  test("applies hysteresis so gaining 1 life does not immediately drop escalation", () => {
    expect(
      deriveMatchMusicIntensity(fakeSnapshot({ lives: [16, 10], turnNumber: 6 }), "escalation"),
    ).toBe("escalation");
    expect(
      deriveMatchMusicIntensity(fakeSnapshot({ lives: [18, 16], turnNumber: 6 }), "escalation"),
    ).toBe("standard");
  });
});

describe("client music engine and ducking bus", () => {
  test("bundles all five curated tracks and keeps output gain below SFX headroom", () => {
    expect(Object.keys(CLIENT_MUSIC_URLS)).toEqual([
      "signature",
      "browsing",
      "lobby",
      "match-standard",
      "match-escalation",
    ]);
    expect(musicOutputGain(0)).toBe(0);
    expect(musicOutputGain(0.4, 1)).toBeGreaterThan(0.05);
    expect(musicOutputGain(0.4, 1)).toBeLessThan(0.15);
    expect(musicOutputGain(1, 1)).toBeLessThanOrEqual(0.35);
  });

  test("falls back cleanly to a silent no-op outside the browser", () => {
    const engine = createClientMusicEngine();
    expect(() => {
      engine.setVolume(0.4);
      engine.setSelection({ track: "browsing", trim: 0.78 });
      engine.close();
    }).not.toThrow();
  });

  test("delivers duck events and match intensity updates cleanly", () => {
    const received: number[] = [];
    const unsub = subscribeMusicDuck((ev) => received.push(ev.factor));
    notifyMusicDuck(0.72, 220);
    expect(received).toEqual([0.72]);
    unsub();

    setMatchMusicIntensity("escalation");
    expect(getMatchMusicIntensity()).toBe("escalation");
    setMatchMusicIntensity(null);
    expect(getMatchMusicIntensity()).toBeNull();
  });

  test("clicking during an in-flight track load does not double-play or silence the incoming track", async () => {
    await withFakeBrowserAudio(async ({ audios, triggerGesture, flushMicrotasks }) => {
      const engine = createClientMusicEngine();
      engine.setVolume(0.5);
      engine.setSelection({ track: "browsing", trim: 0.78 });
      triggerGesture();

      // Track B (browsing) is loading on deck 1; user clicks multiple times before play() resolves.
      expect(audios.length).toBe(2);
      expect(audios[1]!.playCalls).toBe(1);
      triggerGesture();
      triggerGesture();
      expect(audios[1]!.playCalls).toBe(1);

      audios[1]!.resolveLastPlay();
      await flushMicrotasks();

      expect(audios[1]!.paused).toBe(false);
      expect(audios[1]!.volume).toBeGreaterThan(0);
      engine.close();
    });
  });

  test("rapid A -> B -> A and A -> B -> C transitions invalidate stale play() promises", async () => {
    await withFakeBrowserAudio(async ({ audios, triggerGesture, flushMicrotasks }) => {
      const engine = createClientMusicEngine();
      engine.setVolume(0.5);
      engine.setSelection({ track: "browsing", trim: 0.78 });
      triggerGesture();
      audios[1]!.resolveLastPlay();
      await flushMicrotasks();
      expect(audios[1]!.paused).toBe(false);

      // Navigate A -> B, then immediately back to A before B finishes loading.
      engine.setSelection({ track: "lobby", trim: 0.86 });
      expect(audios[0]!.pending.length).toBe(1);
      engine.setSelection({ track: "browsing", trim: 0.78 });
      // Stale B play() resolves late: must pause B and keep A playing.
      audios[0]!.resolveLastPlay();
      await flushMicrotasks();
      expect(audios[0]!.paused).toBe(true);
      expect(audios[1]!.paused).toBe(false);
      expect(audios[1]!.volume).toBeGreaterThan(0);

      // Navigate A -> B -> C while B is loading; src swap aborts B before C resolves.
      engine.setSelection({ track: "lobby", trim: 0.86 });
      engine.setSelection({ track: "match-standard", trim: 0.96 });
      await flushMicrotasks(); // stale B AbortError lands without clearing C's loading flag
      engine.setVolume(0.45); // slider nudge during C load
      audios[0]!.resolveLastPlay(); // C resolves cleanly
      await flushMicrotasks();
      expect(audios[0]!.paused).toBe(false);
      expect(audios[0]!.volume).toBeGreaterThan(0);

      // Rapid A -> B -> A -> B while B is still loading (same src, 2 pending promises resolving together).
      engine.setSelection({ track: "browsing", trim: 0.78 });
      engine.setSelection({ track: "match-standard", trim: 0.96 });
      engine.setSelection({ track: "browsing", trim: 0.78 });
      audios[1]!.resolveLastPlay();
      await flushMicrotasks();
      expect(audios[1]!.paused).toBe(false);
      expect(audios[1]!.volume).toBeGreaterThan(0);

      // Mute to 0 and back while incoming track is loading must not leave both decks paused.
      engine.setSelection({ track: "lobby", trim: 0.86 });
      engine.setVolume(0);
      engine.setVolume(0.5);
      audios[0]!.resolveLastPlay();
      await flushMicrotasks();
      expect(audios[0]!.paused).toBe(false);
      expect(audios[0]!.volume).toBeGreaterThan(0);

      // Silent route arriving while a new load is pending pauses the stale load on resolve.
      engine.setSelection({ track: "match-escalation", trim: 1.0 });
      engine.setSelection({ track: null, trim: 0 });
      audios[1]!.resolveLastPlay();
      await flushMicrotasks();
      expect(audios[1]!.paused).toBe(true);
      engine.close();
    });
  });

  test("shorter duck cues never cut short a longer game-end duck hold", async () => {
    await withFakeBrowserAudio(async ({ audios, triggerGesture, flushMicrotasks }) => {
      const engine = createClientMusicEngine();
      engine.setVolume(0.5);
      engine.setSelection({ track: "match-standard", trim: 0.96 });
      triggerGesture();
      audios[1]!.resolveLastPlay();
      await flushMicrotasks();

      const fullVol = audios[1]!.volume;
      notifyMusicDuck(0.24, 300, 0.5);
      notifyMusicDuck(0.8, 40, 0.1);
      await new Promise((r) => setTimeout(r, 90));
      // After 90 ms (past the 40 ms shorter duck), the 300 ms deep duck must still hold.
      expect(audios[1]!.volume).toBeLessThan(fullVol * 0.4);
      engine.close();
    });
  });

  test("hiding the tab pauses decoding immediately and resumes on return", async () => {
    await withFakeBrowserAudio(async ({ audios, triggerGesture, setHidden, flushMicrotasks }) => {
      const engine = createClientMusicEngine();
      engine.setVolume(0.5);
      engine.setSelection({ track: "browsing", trim: 0.78 });
      triggerGesture();
      audios[1]!.resolveLastPlay();
      await flushMicrotasks();
      expect(audios[1]!.paused).toBe(false);

      setHidden(true);
      expect(audios[1]!.paused).toBe(true);

      setHidden(false);
      audios[1]!.resolveLastPlay();
      await flushMicrotasks();
      expect(audios[1]!.paused).toBe(false);
      engine.close();
    });
  });
});
