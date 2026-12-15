const preference = "spellwake.site.sound";

function remember(on: boolean) {
  try {
    localStorage.setItem(preference, on ? "on" : "off");
  } catch {
    // The button still works for this visit when storage is unavailable.
  }
}

// Wait for a running context before starting any oscillators.
function createMix(ctx: AudioContext) {
  const bus = ctx.createGain();
  bus.gain.value = 0;
  bus.connect(ctx.destination);
  for (const [i, hz] of [73.42, 110, 146.83, 220.18, 293.66, 440.15].entries()) {
    const osc = ctx.createOscillator(),
      gain = ctx.createGain();
    osc.frequency.value = hz;
    const mod = ctx.createOscillator(),
      breath = ctx.createGain();
    mod.frequency.value = 0.056 + i * 0.019;
    breath.gain.value = 0.033 / (1 + i * 0.63);
    gain.gain.value = 0.052 / (1 + i * 0.63);
    mod.connect(breath).connect(gain.gain);
    osc.connect(gain).connect(bus);
    mod.start();
    osc.start();
  }
  return bus;
}

export function ambience(onChange: (enabled: boolean) => void) {
  let context: AudioContext | undefined, mix: GainNode | undefined;
  let enabled = false;
  let held = false;
  function getContext() {
    if (!context || context.state === "closed") {
      context = new AudioContext();
      mix = undefined;
    }
    return context;
  }
  function setEnabled(value: boolean) {
    if (!context || value === enabled) return;
    mix ??= createMix(context);
    enabled = value;
    mix.gain.setTargetAtTime(enabled ? 0.82 : 0, context.currentTime, 0.12);
    onChange(enabled);
    if (enabled && held) void context.suspend().catch(() => setEnabled(false));
  }
  function restore() {
    if (document.hidden) {
      document.addEventListener("visibilitychange", restore, { once: true });
      return;
    }
    try {
      if (localStorage.getItem(preference) !== "on") return;
      const browser = navigator as Navigator & { getAutoplayPolicy?: (type: "audiocontext") => string };
      if (browser.getAutoplayPolicy && browser.getAutoplayPolicy("audiocontext") !== "allowed") return;
      // A new context starts itself when autoplay is allowed. Leave a blocked
      // context silent and reserve resume() for the sound button.
      const ctx = getContext();
      const ready = () => {
        if (ctx.state !== "running") return;
        ctx.onstatechange = null;
        setEnabled(true);
      };
      ctx.onstatechange = ready;
      ready();
    } catch {
      // A first visit, blocked storage or unavailable Web Audio stays silent.
    }
  }
  async function toggle() {
    if (enabled) {
      setEnabled(false);
      remember(false);
      return;
    }
    try {
      const ctx = getContext();
      ctx.onstatechange = null;
      await ctx.resume();
      if (ctx.state !== "running" || enabled) return;
      setEnabled(true);
      remember(true);
      accent(293.66, 3);
    } catch {
      // Keep the control muted and available for a retry.
    }
  }
  function accent(note: number, seconds: number) {
    if (!enabled || !context || !mix) return;
    const t = context.currentTime;
    for (const ratio of [1, 1.5, 2.003, 3.01]) {
      const tone = context.createOscillator(),
        envelope = context.createGain();
      tone.frequency.value = note * ratio;
      tone.frequency.exponentialRampToValueAtTime(note * ratio * 0.995, t + seconds);
      envelope.gain.value = 0.0001;
      envelope.gain.exponentialRampToValueAtTime(0.082 / ratio, t + 0.06);
      envelope.gain.exponentialRampToValueAtTime(0.0001, t + seconds);
      tone.connect(envelope).connect(mix);
      tone.start();
      tone.stop(t + seconds);
    }
  }
  return {
    restore,
    toggle,
    accent,
    hold(value: boolean) {
      if (value === held) return;
      held = value;
      if (context && enabled) {
        void (held ? context.suspend() : context.resume()).catch(() => setEnabled(false));
      }
    },
    close() {
      void context?.close();
    },
  };
}
