import { MENU_TRIM, musicOutputGain } from "./client-music";

const samples = {
  select: "selection.wav",
  menu: "menu-open.wav",
  unseal: "unseal.wav",
  reveal: "reveal.wav",
} as const;
type Cue = keyof typeof samples;
type ButtonCue = "select" | "menu";
type PackCue = "unseal" | "reveal" | "revealAll";

export function interfaceGain(master: number, effects: number): number {
  return musicOutputGain((master * effects) / 10000, MENU_TRIM);
}

// Only action buttons participate. Native controls, navigation, dropdowns,
// card interactions and unmarked dialogs have no implicit sound.
export function buttonCue(target: EventTarget | null): ButtonCue | null {
  if (!(target instanceof Element)) return null;
  const button = target.closest<HTMLButtonElement>("button[data-ui-sound]");
  if (!button || button.matches(
    ':disabled, [aria-disabled="true"], [aria-busy="true"], [data-cancel], [aria-haspopup], [aria-expanded], [role]:not([role="button"])',
  )) return null;
  const sound = button.dataset.uiSound;
  if (sound === "menu") return "menu";
  if (sound !== "select") return null;
  const label = (button.getAttribute("aria-label") || button.textContent || "").trim();
  if (/^(back|go back|close|cancel|dismiss|done|later|got it)\b/i.test(label)) return null;
  return "select";
}

export function createInterfaceAudio() {
  let context: AudioContext | undefined;
  let bus: GainNode | undefined;
  let gain = 0;
  let generation = 0;
  let closed = false;
  let inPacks = false;
  let packGeneration = 0;
  let activePack: { source: AudioBufferSourceNode; level: GainNode } | null = null;
  const buffers = new Map<Cue, Promise<AudioBuffer | null>>();
  const abort = new AbortController();

  function load(ctx: AudioContext, cue: Cue) {
    const cached = buffers.get(cue);
    if (cached) return cached;
    const url = (import.meta.env.BASE_URL ?? "/") + "effects/" + samples[cue];
    const pending = fetch(url, { signal: abort.signal })
      .then(async (response) => {
        if (!response.ok) throw new Error("Interface sound unavailable");
        return ctx.decodeAudioData(await response.arrayBuffer());
      })
      .catch(() => {
        buffers.delete(cue);
        return null;
      });
    buffers.set(cue, pending);
    return pending;
  }

  function warmPacks() {
    if (context && inPacks && gain && !document.hidden) {
      void load(context, "unseal");
      void load(context, "reveal");
    }
  }

  // Warm both short samples on the first gesture, independently of Music.
  function unlock() {
    if (closed || !gain || document.hidden || typeof AudioContext === "undefined") return;
    if (!context) {
      try {
        const ctx = new AudioContext({ latencyHint: "interactive" });
        bus = ctx.createGain();
        bus.gain.value = gain;
        bus.connect(ctx.destination);
        context = ctx;
        void load(ctx, "select");
        void load(ctx, "menu");
        warmPacks();
      } catch {
        return;
      }
    }
    if (context.state === "suspended") void context.resume().catch(() => {});
  }

  function syncGain() {
    if (!gain || document.hidden) {
      generation++;
      stopPack();
    }
    if (bus) bus.gain.value = document.hidden ? 0 : gain;
  }

  async function play(cue: ButtonCue) {
    unlock();
    if (closed || !context || !bus || !gain || document.hidden) return;
    const token = ++generation;
    const start = performance.now();
    const buffer = await load(context, cue);
    // A late network response must never sound like a later action.
    if (!buffer || token !== generation || performance.now() - start > 120 ||
        context.state !== "running" || document.hidden) return;
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.connect(bus);
    source.start();
  }

  function stopPack() {
    packGeneration++;
    if (!context || !activePack) return;
    const now = context.currentTime;
    activePack.level.gain.setTargetAtTime(0, now, 0.015);
    activePack.source.stop(now + 0.086);
    activePack = null;
  }

  async function playPack(cue: PackCue) {
    unlock();
    if (closed || !context || !bus || !gain || document.hidden) return;
    // One voice for the whole opening. Rapid reveals replace the previous
    // tail instead of stacking a shimmer for every card.
    stopPack();
    const token = packGeneration;
    const start = performance.now();
    const buffer = await load(context, cue === "unseal" ? "unseal" : "reveal");
    if (!buffer || token !== packGeneration || document.hidden ||
        context.state !== "running" || performance.now() - start > 300) return;

    const source = context.createBufferSource();
    const level = context.createGain();
    source.buffer = buffer;
    source.playbackRate.value = cue === "revealAll" ? 0.84 : 1;
    level.gain.value = cue === "revealAll" ? 1.07 : 1;
    source.connect(level);
    level.connect(bus);
    activePack = { source, level };
    source.onended = () => {
      if (activePack?.source === source) activePack = null;
      source.disconnect();
      level.disconnect();
    };
    source.start();
  }

  window.addEventListener("pointerdown", unlock, true);
  window.addEventListener("keydown", unlock, true);
  document.addEventListener("visibilitychange", syncGain);
  return {
    play,
    playPack,
    stopPack,
    setGain(value: number, packLibrary = false) {
      gain = value;
      inPacks = packLibrary;
      syncGain();
      warmPacks();
    },
    close() {
      closed = true;
      stopPack();
      generation++;
      abort.abort();
      window.removeEventListener("pointerdown", unlock, true);
      window.removeEventListener("keydown", unlock, true);
      document.removeEventListener("visibilitychange", syncGain);
      void context?.close().catch(() => {});
    },
  };
}
