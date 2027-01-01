import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { subscribeMusicDuck, type DuckEvent, type MatchMusicIntensity } from "./audio-ducking";
import type { MatchmakingMusic } from "./matchmaking-music";

const MUSIC_ROOT = (import.meta.env.BASE_URL ?? "/") + "music/";
export const CLIENT_MUSIC_URLS = {
  browsing: MUSIC_ROOT + "the-sleeping-kingdom.mp3",
  builder: MUSIC_ROOT + "ink-and-ivory.mp3",
  searching: MUSIC_ROOT + "searching.mp3",
  match: MUSIC_ROOT + "a-quiet-war.mp3",
};
export type ClientMusicTrackId = keyof typeof CLIENT_MUSIC_URLS;

const CUE_URLS = {
  found: MUSIC_ROOT + "soulbind.mp3",
  ready: MUSIC_ROOT + "play-out.mp3",
};

// Interface effects were mixed against the unattenuated menu master.
// Give both the same gain at matching slider settings.
export const MENU_TRIM = 0.78;
const MUSIC_HEADROOM = 0.34;
const CROSSFADE_SECONDS = 2.4;
const CURVE_STEPS = 32;

export type ClientMusicSelection = {
  track: ClientMusicTrackId | null;
  cue?: keyof typeof CUE_URLS;
  /** Context trim relative to the user's Music × Master volume. */
  trim: number;
};

export type ClientMusicRouteContext = {
  pathname: string;
  isEntering: boolean;
  isRestricted: boolean;
  matchIntensity: MatchMusicIntensity | null;
  queue?: MatchmakingMusic | null;
  roomId?: string | null;
};

const MATCH_ROUTE_RE =
  /^\/match(?:\/|$)|^\/spectate\/[^/]+|^\/league\/history\/[^/]+/;
const BUILDER_ROUTE_RE =
  /^\/(?:decks\/(?!import\/?$)[^/]+|cubes\/[^/]+|events\/[^/]+\/deckbuild|open-play\/custom-cards\/[^/]+)\/?$/;
const SILENT_ROUTE_RE =
  /^\/(?:auth|claim|patreon|agreement|privacy|terms|policy|crucible|formats)(?:\/|$)/;

/** Map the active app screen + match tension to one cohesive soundtrack tier. */
export function resolveClientMusicSelection(
  context: ClientMusicRouteContext,
): ClientMusicSelection {
  const path = context.pathname || "/";
  if (SILENT_ROUTE_RE.test(path) || context.isEntering || context.isRestricted) {
    return { track: null, trim: 0 };
  }
  const queue = context.queue;
  if (path === "/collection/decks" && queue) {
    if (queue.phase === "searching") return { track: "searching", trim: 0.96 };
    if (queue.phase === "found" || queue.phase === "loading") {
      return { track: "searching", trim: 0.96, cue: "found" };
    }
  }
  if (path === "/match" && queue && "roomId" in queue && queue.roomId === context.roomId) {
    if (queue.phase === "failed") return { track: "browsing", trim: MENU_TRIM };
    if (queue.phase !== "ready") return { track: "searching", trim: 0.96, cue: "found" };
    return { track: "match", trim: 0.96, cue: "ready" };
  }
  if (MATCH_ROUTE_RE.test(path)) {
    const trim = { calm: 0.94, standard: 0.96, escalation: 1 };
    return { track: "match", trim: trim[context.matchIntensity ?? "standard"] };
  }
  if (BUILDER_ROUTE_RE.test(path)) return { track: "builder", trim: 0.86 };
  return { track: "browsing", trim: MENU_TRIM };
}

/**
 * Derive adaptive match music intensity from the authoritative snapshot, with
 * hysteresis so life-gain across a boundary never ping-pongs tracks and lethal
 * damage (life <= 0) never lowers intensity during the end-of-game stinger.
 */
export function deriveMatchMusicIntensity(
  snapshot: PlayerSnapshot,
  previous: MatchMusicIntensity | null = null,
): MatchMusicIntensity {
  const seatCount = snapshot.players.length;
  const allLives = snapshot.players
    .map((p) => Number.parseInt(String(p.life), 10))
    .filter((l) => Number.isFinite(l));
  // In 1v1, keep lethal life (<= 0) so game-end stays escalated; in multiplayer, check living seats
  // so a single early elimination does not lock a 4-player table into escalation forever.
  const activeLives = seatCount >= 3 ? allLives.filter((l) => l > 0) : allLives;
  const lives = activeLives.length > 0 ? activeLives : allLives;
  const maxLife = lives.length > 0 ? Math.max(...lives) : 20;
  const minLife = lives.length > 0 ? Math.min(...lives) : 20;
  // Infer 40-life Commander/multiplayer scale when 3+ seats or high life totals are present.
  const baseline = seatCount >= 3 || maxLife >= 30 ? 40 : 20;
  const escalateAt = Math.round(baseline * 0.4); // <= 8 in 20-life, <= 16 in 40-life
  const relaxAt = Math.round(baseline * 0.55); // > 11 in 20-life, > 22 in 40-life

  const battlefieldZones = new Set(
    snapshot.zones.filter((z) => z.zoneType === "battlefield").map((z) => z.handle),
  );
  const battlefieldCount = snapshot.visibleObjects.filter((obj) =>
    battlefieldZones.has(obj.zone),
  ).length;
  const attackers = snapshot.combat?.attackers?.length ?? 0;
  const rawTurn = snapshot.turn ? Number.parseInt(String(snapshot.turn.number), 10) : 1;
  const turn = Number.isFinite(rawTurn) ? rawTurn : 1;

  const highStakes =
    minLife <= escalateAt ||
    attackers >= 4 ||
    (turn >= 9 && battlefieldCount >= 10);

  if (highStakes) return "escalation";
  if (previous === "escalation" && (minLife <= relaxAt || turn >= 8)) {
    return "escalation";
  }

  // Ease back the same score slightly during opening multiplayer turns.
  if (seatCount >= 3 && turn <= 5 && minLife > Math.round(baseline * 0.6)) {
    return "calm";
  }

  return "standard";
}

/** Perceptual gain mapping for music volume in [0, 1]. */
export function musicOutputGain(volume: number, trim = 1): number {
  if (!Number.isFinite(volume) || volume <= 0 || !Number.isFinite(trim) || trim <= 0) {
    return 0;
  }
  const v = Math.min(1, Math.max(0, volume));
  const t = Math.min(1.2, Math.max(0, trim));
  return Math.pow(v, 1.45) * MUSIC_HEADROOM * t;
}

/** Equal-power fade curve between `from` and `to` (sin for fade-in, cos for fade-out). */
function equalPowerCurve(from: number, to: number): Float32Array<ArrayBuffer> {
  const curve = new Float32Array(new ArrayBuffer(CURVE_STEPS * 4));
  const rising = to >= from;
  for (let i = 0; i < CURVE_STEPS; i++) {
    const u = i / (CURVE_STEPS - 1);
    const shape = rising ? Math.sin((u * Math.PI) / 2) : 1 - Math.cos((u * Math.PI) / 2);
    curve[i] = from + (to - from) * shape;
  }
  return curve;
}

export interface ClientMusicEngine {
  setVolume(volume: number): void;
  setSelection(selection: ClientMusicSelection): void;
  close(): void;
}

type Deck = {
  audio: HTMLAudioElement;
  gain: GainNode | null;
  track: ClientMusicTrackId | null;
  targetGain: number;
  loading: boolean;
  /** Ownership generation of the most recent transition/pause that claimed this deck. */
  ownerGen: number;
};

function resolveAbsoluteUrl(url: string): string {
  try {
    return new URL(url, window.location.href).href;
  } catch {
    return url;
  }
}

export function createClientMusicEngine(): ClientMusicEngine {
  if (typeof window === "undefined" || typeof Audio === "undefined") {
    return {
      setVolume() {},
      setSelection() {},
      close() {},
    };
  }

  let ctx: AudioContext | null = null;
  let masterGain: GainNode | null = null;
  let duckGain: GainNode | null = null;
  let decks: [Deck, Deck] | null = null;
  let activeIndex: 0 | 1 = 0;

  let userVolume = 0;
  let selection: ClientMusicSelection = { track: null, trim: 0 };
  // During Play Out the requested match waits behind the fading search loop.
  let requested = selection;
  let bedLevel = 1;
  let foundAt: number | null = null;
  let cueTimer: number | null = null;
  type Cue = { audio: HTMLAudioElement; gain: GainNode | null };
  const cues = new Map<keyof typeof CUE_URLS, Cue>();
  let unlocked = false;
  let disposed = false;

  // Monotonic generation invalidates any stale async play() promise on route/volume changes.
  let transitionGen = 0;
  let pendingIndex: 0 | 1 | null = null;
  let pendingTrack: ClientMusicTrackId | null = null;

  let duckFactor = 1;
  let duckReleaseAt = 0;
  let duckReleaseSeconds = 0.42;
  let duckTimer: number | null = null;
  let fadeTimers: [number | null, number | null] = [null, null];
  const lastTimeByTrack = new Map<ClientMusicTrackId, number>();

  function effectiveMaster(): number {
    if (disposed || document.hidden) return 0;
    return musicOutputGain(userVolume, selection.trim);
  }

  function applyDirectVolumes(): void {
    if (!decks) return;
    const base = effectiveMaster() * duckFactor;
    for (const cue of cues.values()) {
      if (!cue.gain) cue.audio.volume = Math.min(1, base);
    }
    for (const deck of decks) {
      if (!deck.gain) {
        deck.audio.volume = Math.min(1, Math.max(0, base * deck.targetGain));
      }
    }
  }

  function rememberPosition(deck: Deck): void {
    if (!deck.track || deck.track === "searching") return;
    const t = deck.audio.currentTime;
    const dur = deck.audio.duration;
    if (Number.isFinite(t) && t > 1 && (!Number.isFinite(dur) || t < dur - 6)) {
      lastTimeByTrack.set(deck.track, t);
    } else {
      lastTimeByTrack.delete(deck.track);
    }
  }

  function clearFadeTimer(index: 0 | 1): void {
    if (fadeTimers[index] !== null) {
      window.clearTimeout(fadeTimers[index]!);
      fadeTimers[index] = null;
    }
  }

  function cancelGainAt(param: AudioParam, now: number): number {
    if (typeof param.cancelAndHoldAtTime === "function") {
      try {
        param.cancelAndHoldAtTime(now);
        return param.value;
      } catch {
        // Fall through on engines where cancelAndHoldAtTime throws.
      }
    }
    const current = param.value;
    param.cancelScheduledValues(now);
    param.setValueAtTime(current, now);
    return current;
  }

  function rampDeck(
    index: 0 | 1,
    target: number,
    seconds: number,
    stopWhenSilent: boolean,
  ): void {
    if (!decks) return;
    const deck = decks[index];
    deck.targetGain = target;
    clearFadeTimer(index);
    if (ctx && deck.gain) {
      const now = ctx.currentTime;
      const startVal = cancelGainAt(deck.gain.gain, now);
      if (seconds <= 0.02 || Math.abs(target - startVal) < 0.001) {
        deck.gain.gain.setValueAtTime(target, now);
      } else if (typeof deck.gain.gain.setValueCurveAtTime === "function") {
        deck.gain.gain.setValueCurveAtTime(equalPowerCurve(startVal, target), now, seconds);
      } else {
        deck.gain.gain.linearRampToValueAtTime(target, now + seconds);
      }
    } else {
      applyDirectVolumes();
    }
    if (stopWhenSilent && target <= 0.001) {
      const ownerAtRamp = deck.ownerGen;
      fadeTimers[index] = window.setTimeout(() => {
        fadeTimers[index] = null;
        if (deck.ownerGen === ownerAtRamp && deck.targetGain <= 0.001 && !deck.loading) {
          rememberPosition(deck);
          deck.audio.pause();
          deck.track = null;
        }
      }, Math.round((seconds + 0.12) * 1000));
    }
  }

  function pauseAllImmediate(clearTracks: boolean): void {
    const gen = ++transitionGen;
    pendingIndex = null;
    pendingTrack = null;
    if (!decks) return;
    for (const index of [0, 1] as const) {
      clearFadeTimer(index);
      const deck = decks[index];
      rememberPosition(deck);
      deck.ownerGen = gen;
      deck.loading = false;
      deck.targetGain = 0;
      if (ctx && deck.gain) {
        cancelGainAt(deck.gain.gain, ctx.currentTime);
        deck.gain.gain.setValueAtTime(0, ctx.currentTime);
      }
      deck.audio.pause();
      if (clearTracks) deck.track = null;
    }
  }

  function syncMasterGain(timeConstant = 0.08): void {
    const target = effectiveMaster();
    if (ctx && masterGain) {
      const now = ctx.currentTime;
      masterGain.gain.setTargetAtTime(target, now, timeConstant);
    } else {
      applyDirectVolumes();
    }
  }

  function ensureGraph(): boolean {
    if (disposed) return false;
    if (decks) return true;
    try {
      const makeAudio = (): HTMLAudioElement => {
        const el = new Audio();
        el.loop = true;
        el.preload = "none";
        el.crossOrigin = "anonymous";
        return el;
      };
      const a0 = makeAudio();
      const a1 = makeAudio();
      if (typeof AudioContext !== "undefined") {
        const audioCtx = new AudioContext({ latencyHint: "playback" });
        const mGain = audioCtx.createGain();
        const dGain = audioCtx.createGain();
        const g0 = audioCtx.createGain();
        const g1 = audioCtx.createGain();
        mGain.gain.value = effectiveMaster();
        dGain.gain.value = duckFactor;
        g0.gain.value = 0;
        g1.gain.value = 0;
        if (typeof audioCtx.createMediaElementSource === "function") {
          const s0 = audioCtx.createMediaElementSource(a0);
          const s1 = audioCtx.createMediaElementSource(a1);
          s0.connect(g0).connect(dGain);
          s1.connect(g1).connect(dGain);
          dGain.connect(mGain).connect(audioCtx.destination);
          ctx = audioCtx;
          masterGain = mGain;
          duckGain = dGain;
          decks = [
            { audio: a0, gain: g0, track: null, targetGain: 0, loading: false, ownerGen: 0 },
            { audio: a1, gain: g1, track: null, targetGain: 0, loading: false, ownerGen: 0 },
          ];
          return true;
        }
        void audioCtx.close().catch(() => {});
      }
      decks = [
        { audio: a0, gain: null, track: null, targetGain: 0, loading: false, ownerGen: 0 },
        { audio: a1, gain: null, track: null, targetGain: 0, loading: false, ownerGen: 0 },
      ];
      return true;
    } catch {
      return false;
    }
  }

  function crossfadeToTrack(want: ClientMusicTrackId): void {
    if (!decks) return;
    const outgoingIndex = activeIndex;
    const incomingIndex: 0 | 1 = outgoingIndex === 0 ? 1 : 0;
    const outgoing = decks[outgoingIndex];
    const incoming = decks[incomingIndex];

    // If a load for this exact track on the incoming deck is already in flight, let it land.
    if (pendingIndex === incomingIndex && pendingTrack === want && incoming.loading) {
      return;
    }

    // Fast reversal (A -> B -> A): if `want` is still fading out on the standby deck
    // (and not currently loading a new transition), reverse the crossfade in place.
    if (
      pendingIndex !== incomingIndex &&
      incoming.track === want &&
      !incoming.loading &&
      !incoming.audio.paused
    ) {
      const gen = ++transitionGen;
      pendingIndex = null;
      pendingTrack = null;
      incoming.ownerGen = gen;
      incoming.audio.loop = true;
      activeIndex = incomingIndex;
      rampDeck(incomingIndex, bedLevel, CROSSFADE_SECONDS * 0.65, false);
      rampDeck(outgoingIndex, 0, CROSSFADE_SECONDS * 0.65, true);
      return;
    }

    const gen = ++transitionGen;
    pendingIndex = incomingIndex;
    pendingTrack = want;
    clearFadeTimer(incomingIndex);

    const url = CLIENT_MUSIC_URLS[want];
    const absUrl = resolveAbsoluteUrl(url);
    incoming.ownerGen = gen;
    incoming.track = want;
    incoming.loading = true;
    incoming.audio.loop = true;
    if (incoming.audio.src !== absUrl) {
      incoming.audio.src = url;
    }
    const resumeAt = lastTimeByTrack.get(want) ?? 0;
    try {
      incoming.audio.currentTime = resumeAt;
    } catch {
      // Some engines ignore currentTime before metadata loads; starts cleanly at 0.
    }

    if (ctx && incoming.gain) {
      cancelGainAt(incoming.gain.gain, ctx.currentTime);
      incoming.gain.gain.setValueAtTime(0, ctx.currentTime);
    }
    incoming.targetGain = 0;

    void incoming.audio
      .play()
      .then(() => {
        // If a newer transition/pause already claimed this deck, do not touch it at all.
        if (incoming.ownerGen !== gen) return;
        incoming.loading = false;
        if (
          disposed ||
          gen !== transitionGen ||
          selection.track !== want ||
          document.hidden ||
          userVolume <= 0
        ) {
          incoming.audio.pause();
          if (incomingIndex !== activeIndex) {
            incoming.track = null;
          }
          if (gen === transitionGen) {
            pendingIndex = null;
            pendingTrack = null;
          }
          return;
        }
        pendingIndex = null;
        pendingTrack = null;
        activeIndex = incomingIndex;
        const fromQueue = outgoing.track === "searching" && want === "match";
        const fadeSec = fromQueue ? 2.8 : outgoing.track ? CROSSFADE_SECONDS : 1.4;
        rampDeck(incomingIndex, bedLevel, fadeSec, false);
        if (outgoing.track) {
          rampDeck(outgoingIndex, 0, fromQueue ? 0.5 : fadeSec, true);
        }
      })
      .catch(() => {
        if (incoming.ownerGen !== gen) return;
        incoming.loading = false;
        if (gen === transitionGen) {
          incoming.track = null;
          pendingIndex = null;
          pendingTrack = null;
        }
      });
  }

  // Warm both short one-shots once a search is audible. They share the music
  // master and effects ducking, but never inherit the search loop's fade.
  function prepareCues(): void {
    if (cues.size) return;
    for (const id of ["found", "ready"] as const) {
      const audio = new Audio();
      audio.crossOrigin = "anonymous";
      audio.preload = "auto";
      audio.src = CUE_URLS[id];
      const gain = ctx?.createGain() ?? null;
      if (ctx && gain && duckGain) {
        ctx.createMediaElementSource(audio).connect(gain).connect(duckGain);
      }
      cues.set(id, { audio, gain });
    }
  }

  function playCue(id: keyof typeof CUE_URLS): void {
    const cue = cues.get(id);
    if (!cue) return;
    if (ctx && cue.gain) {
      cancelGainAt(cue.gain.gain, ctx.currentTime);
      cue.gain.gain.setValueAtTime(1, ctx.currentTime);
    } else {
      applyDirectVolumes();
    }
    cue.audio.currentTime = 0;
    void cue.audio.play().catch(() => {});
  }

  function resetSequence(): void {
    if (cueTimer !== null) window.clearTimeout(cueTimer);
    cueTimer = null;
    foundAt = null;
    for (const cue of cues.values()) cue.audio.pause();
    selection = requested;
    bedLevel = 1;
  }

  function fadeSearch(level: number, seconds: number): void {
    bedLevel = level;
    if (decks?.[activeIndex].track === "searching") {
      rampDeck(activeIndex, level, seconds, false);
    }
  }

  function playOut(): void {
    playCue("ready");
    fadeSearch(0, 3.5);
    const found = cues.get("found");
    if (ctx && found?.gain) {
      const now = ctx.currentTime;
      found.gain.gain.setValueAtTime(1, now);
      found.gain.gain.linearRampToValueAtTime(0, now + 1.8);
    } else {
      found?.audio.pause();
    }
    cueTimer = window.setTimeout(() => {
      cueTimer = null;
      found?.audio.pause();
      selection = requested;
      bedLevel = 1;
      syncPlayback();
    }, 3000);
  }

  function select(next: ClientMusicSelection): void {
    if (requested.track === next.track && requested.cue === next.cue && requested.trim === next.trim) {
      return;
    }
    const previous = requested;
    requested = next;
    if (next.cue === "ready" && previous.cue === "found" && foundAt !== null) {
      // Keep the attack of Soulbind audible even when the table is ready instantly.
      // Only the score waits. Input and the deal proceed independently.
      if (cueTimer !== null) window.clearTimeout(cueTimer);
      cueTimer = window.setTimeout(playOut, Math.max(0, foundAt + 3400 - performance.now()));
      return;
    }
    if (next.cue !== previous.cue || next.track !== previous.track) resetSequence();
    selection = next;
    syncMasterGain(0.25);
    syncPlayback();
    if (next.cue === "found" && unlocked && effectiveMaster() > 0 && decks) {
      foundAt = performance.now();
      playCue("found");
      fadeSearch(0.29, 0.65);
      cueTimer = window.setTimeout(() => {
        cueTimer = null;
        fadeSearch(0.42, 5.35);
      }, 650);
    }
  }

  function syncPlayback(): void {
    if (disposed) return;
    const want = selection.track;

    // Silent route or muted: cancel any pending transition and fade out cleanly.
    if (!want || userVolume <= 0) {
      transitionGen++;
      pendingIndex = null;
      pendingTrack = null;
      if (decks) {
        if (document.hidden) {
          pauseAllImmediate(!want);
        } else {
          const fadeSec = userVolume <= 0 ? 0.25 : 1.2;
          rampDeck(0, 0, fadeSec, true);
          rampDeck(1, 0, fadeSec, true);
        }
      }
      return;
    }

    if (!unlocked || document.hidden) return;
    if (!ensureGraph() || !decks) return;
    if (want === "searching") prepareCues();
    if (ctx && ctx.state === "suspended") {
      void ctx.resume().catch(() => {});
    }
    syncMasterGain(0.12);

    const current = decks[activeIndex];
    // Already playing the desired track: cancel any competing pending transition and ensure unity gain.
    if (current.track === want) {
      if (pendingIndex !== null && pendingTrack !== want) {
        const staleIndex = pendingIndex;
        transitionGen++;
        pendingIndex = null;
        pendingTrack = null;
        rampDeck(staleIndex, 0, 0.3, true);
      }
      if (current.audio.paused) {
        const gen = ++transitionGen;
        pendingIndex = null;
        pendingTrack = null;
        current.ownerGen = gen;
        current.loading = true;
        current.audio.loop = true;
        void current.audio
          .play()
          .then(() => {
            if (current.ownerGen !== gen) return;
            current.loading = false;
            if (disposed || gen !== transitionGen || selection.track !== want || document.hidden || userVolume <= 0) {
              current.audio.pause();
              return;
            }
            rampDeck(activeIndex, bedLevel, 0.9, false);
          })
          .catch(() => {
            if (current.ownerGen !== gen) return;
            current.loading = false;
          });
      } else if (current.targetGain !== bedLevel) {
        rampDeck(activeIndex, bedLevel, 1.0, false);
      }
      return;
    }

    crossfadeToTrack(want);
  }

  function scheduleDuckRelease(): void {
    if (duckTimer !== null) {
      window.clearTimeout(duckTimer);
      duckTimer = null;
    }
    const waitMs = Math.max(0, duckReleaseAt - Date.now());
    duckTimer = window.setTimeout(() => {
      duckTimer = null;
      if (Date.now() + 5 < duckReleaseAt) {
        scheduleDuckRelease();
        return;
      }
      const rel = duckReleaseSeconds;
      duckFactor = 1;
      duckReleaseAt = 0;
      duckReleaseSeconds = 0.42;
      if (ctx && duckGain) {
        duckGain.gain.setTargetAtTime(1, ctx.currentTime, rel);
      } else {
        applyDirectVolumes();
      }
    }, waitMs);
  }

  function handleDuck(event: DuckEvent): void {
    if (disposed || !decks) return;
    duckFactor = Math.min(duckFactor, event.factor);
    duckReleaseAt = Math.max(duckReleaseAt, Date.now() + event.holdMs);
    duckReleaseSeconds = Math.max(duckReleaseSeconds, event.releaseSeconds);
    if (ctx && duckGain) {
      const now = ctx.currentTime;
      duckGain.gain.cancelScheduledValues(now);
      duckGain.gain.setTargetAtTime(duckFactor, now, 0.035);
    } else {
      applyDirectVolumes();
    }
    scheduleDuckRelease();
  }

  const unsubscribeDuck = subscribeMusicDuck(handleDuck);

  const onUnlock = () => {
    if (disposed) return;
    const wasUnlocked = unlocked;
    unlocked = true;
    // Only kick playback on first unlock or if active deck is genuinely paused/unstarted.
    if (!wasUnlocked || (decks && !decks[activeIndex].track && pendingIndex === null) || (decks && decks[activeIndex].audio.paused && pendingIndex === null)) {
      syncPlayback();
    } else if (ctx && ctx.state === "suspended") {
      void ctx.resume().catch(() => {});
    }
  };

  const onVisibility = () => {
    if (disposed) return;
    if (document.hidden) {
      resetSequence();
      syncMasterGain(0.03);
      pauseAllImmediate(false);
      if (ctx && ctx.state === "running") {
        void ctx.suspend().catch(() => {});
      }
    } else {
      if (ctx && ctx.state === "suspended") {
        void ctx.resume().catch(() => {});
      }
      syncMasterGain(0.1);
      syncPlayback();
    }
  };

  const unlockEvents = ["pointerdown", "keydown", "touchend"] as const;
  for (const ev of unlockEvents) window.addEventListener(ev, onUnlock, true);
  document.addEventListener("visibilitychange", onVisibility);

  return {
    setVolume(volume: number) {
      userVolume = Number.isFinite(volume) ? Math.min(1, Math.max(0, volume)) : 0;
      if (!userVolume) resetSequence();
      syncMasterGain(0.06);
      syncPlayback();
    },
    setSelection: select,
    close() {
      if (disposed) return;
      disposed = true;
      transitionGen++;
      pendingIndex = null;
      pendingTrack = null;
      unsubscribeDuck();
      resetSequence();
      for (const { audio } of cues.values()) {
        audio.removeAttribute("src");
        audio.load();
      }
      cues.clear();
      if (duckTimer !== null) window.clearTimeout(duckTimer);
      clearFadeTimer(0);
      clearFadeTimer(1);
      for (const ev of unlockEvents) window.removeEventListener(ev, onUnlock, true);
      document.removeEventListener("visibilitychange", onVisibility);
      if (decks) {
        for (const deck of decks) {
          deck.audio.pause();
          deck.audio.removeAttribute("src");
          deck.audio.load();
        }
        decks = null;
      }
      if (ctx && ctx.state !== "closed") {
        void ctx.close().catch(() => {});
      }
      ctx = null;
      masterGain = null;
      duckGain = null;
    },
  };
}
