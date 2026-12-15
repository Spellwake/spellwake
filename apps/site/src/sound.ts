export function ambience() {
  let context: AudioContext | undefined, mix: GainNode | undefined;
  let enabled = false;
  async function toggle() {
    if (!context) {
      const ctx = (context = new AudioContext());
      const bus = (mix = ctx.createGain());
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
    }
    await context.resume();
    enabled = !enabled;
    mix!.gain.setTargetAtTime(enabled ? 0.82 : 0, context.currentTime, 0.12);
    return enabled;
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
    toggle,
    accent,
    hold(value: boolean) {
      if (context && enabled) void (value ? context.suspend() : context.resume());
    },
    close() {
      void context?.close();
    },
  };
}
