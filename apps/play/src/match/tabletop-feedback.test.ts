import { describe, expect, it } from "bun:test";
import {
  buildFeedbackPlan,
  classifyImpactTier,
  MAX_CLIENT_VFX_MS,
  normalizeAudioSettings,
  playTabletopAudioCue,
} from "./tabletop-feedback";

describe("tabletop-feedback", () => {
  it("scales audio/VFX intensity cleanly across impact tiers", () => {
    expect(classifyImpactTier("card_draw")).toBe("subtle");
    expect(classifyImpactTier("damage", 2)).toBe("standard");
    expect(classifyImpactTier("damage", 5)).toBe("heavy");
    expect(classifyImpactTier("damage", 10)).toBe("epic");
    expect(classifyImpactTier("board_wipe")).toBe("epic");

    const normal = normalizeAudioSettings({ masterVolume: 1, sfxVolume: 1 });
    const drawPlan = buildFeedbackPlan("card_draw", normal);
    const wipePlan = buildFeedbackPlan("board_wipe", normal);
    expect(wipePlan.gain).toBeGreaterThan(drawPlan.gain);
    expect(wipePlan.cameraShakePx).toBeGreaterThan(drawPlan.cameraShakePx);
    expect(wipePlan.durationMs).toBeLessThanOrEqual(MAX_CLIENT_VFX_MS);
  });

  it("honors Spike Fast Mode, prefers-reduced-motion, mute, and negative volume clamping", () => {
    const fast = normalizeAudioSettings({ spikeFastMode: true });
    const standard = normalizeAudioSettings({ spikeFastMode: false });
    const fastPlan = buildFeedbackPlan("board_wipe", fast);
    const stdPlan = buildFeedbackPlan("board_wipe", standard);
    expect(fastPlan.durationMs).toBeLessThan(stdPlan.durationMs);
    expect(fastPlan.cameraShakePx).toBeLessThan(stdPlan.cameraShakePx);

    const reduced = normalizeAudioSettings({}, true);
    const reducedPlan = buildFeedbackPlan("lethal_hit", reduced);
    expect(reducedPlan.durationMs).toBe(0);
    expect(reducedPlan.cameraShakePx).toBe(0);
    expect(reducedPlan.particleBudget).toBe(0);

    const muted = normalizeAudioSettings({ muted: true });
    expect(buildFeedbackPlan("lethal_hit", muted).gain).toBe(0);

    // Negative unnormalized volumes must clamp individually instead of multiplying to positive.
    const negPlan = buildFeedbackPlan("lethal_hit", {
      masterVolume: -1,
      sfxVolume: -1,
      ambienceVolume: 0,
      muted: false,
      spikeFastMode: false,
      reducedMotion: false,
    });
    expect(negPlan.gain).toBe(0);
  });

  it("guards playTabletopAudioCue against suspended/closed contexts, NaN inputs, and cleans up nodes", () => {
    const plan = buildFeedbackPlan(
      "spell_cast",
      normalizeAudioSettings({ masterVolume: 1, sfxVolume: 1 }),
    );
    const suspended = { state: "suspended" } as unknown as AudioContext;
    expect(playTabletopAudioCue(suspended, plan)).toBe(false);
    const closed = { state: "closed" } as unknown as AudioContext;
    expect(playTabletopAudioCue(closed, plan)).toBe(false);

    let oscDisconnected = false;
    let gainDisconnected = false;
    let stopAt = 0;
    let capturedOnEnded: (() => void) | null = null;
    const fakeOsc = {
      type: "sine",
      frequency: {
        setValueAtTime: () => {},
        exponentialRampToValueAtTime: () => {},
      },
      connect: () => {},
      disconnect: () => {
        oscDisconnected = true;
      },
      start: () => {},
      stop: (t: number) => {
        stopAt = t;
      },
      set onended(fn: (() => void) | null) {
        capturedOnEnded = fn;
      },
    };
    const fakeGain = {
      gain: {
        setValueAtTime: () => {},
        linearRampToValueAtTime: () => {},
        exponentialRampToValueAtTime: () => {},
      },
      connect: () => {},
      disconnect: () => {
        gainDisconnected = true;
      },
    };
    const running = {
      state: "running",
      currentTime: 10,
      destination: {},
      createOscillator: () => fakeOsc,
      createGain: () => fakeGain,
    } as unknown as AudioContext;

    expect(
      playTabletopAudioCue(running, {
        ...plan,
        gain: Number.NaN,
      }),
    ).toBe(false);

    expect(
      playTabletopAudioCue(running, {
        ...plan,
        durationMs: 5000,
        frequencyHz: Number.NaN,
        endFrequencyHz: -10,
      }),
    ).toBe(true);
    expect(stopAt).toBeLessThanOrEqual(11.2);
    expect(capturedOnEnded).not.toBeNull();
    capturedOnEnded!();
    expect(oscDisconnected).toBe(true);
    expect(gainDisconnected).toBe(true);
  });
});
