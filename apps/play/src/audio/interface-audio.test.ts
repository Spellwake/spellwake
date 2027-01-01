import { describe, expect, test } from "bun:test";
import { readPreferences } from "../match/table-panels";
import { musicOutputGain, resolveClientMusicSelection } from "./client-music";
import { createInterfaceAudio, interfaceGain } from "./interface-audio";

describe("interface sound levels", () => {
  test("the default sliders preserve the relative gain of the menu preview", () => {
    const { master, effects, music } = readPreferences(null);
    expect([master, effects, music]).toEqual([80, 80, 80]);
    const menu = resolveClientMusicSelection({
      pathname: "/collection/decks", isEntering: false, isRestricted: false, matchIntensity: null,
    });
    expect(interfaceGain(master, effects)).toBeGreaterThan(0);
    expect(interfaceGain(master, effects)).toBe(musicOutputGain(master * music / 10000, menu.trim));
  });

  test("saved levels still win, and Music can be muted independently", () => {
    expect(readPreferences({ music: 50 }).music).toBe(50);
    const prefs = readPreferences({ music: 0, effects: 30 });
    expect(interfaceGain(prefs.master, prefs.effects)).toBeGreaterThan(0);
    expect(interfaceGain(80, 30)).toBeLessThan(interfaceGain(80, 80));
    expect(interfaceGain(0, 80)).toBe(0);
    expect(interfaceGain(80, 0)).toBe(0);
  });
});

test("one-shot playback caches samples, skips stale loads and respects mute and visibility", async () => {
  const global = globalThis as Record<string, unknown>;
  const doc = Object.assign(new EventTarget(), { hidden: false });
  const played: string[] = [];
  const requests: string[] = [];
  const levels: number[][] = [];
  const stopped: string[] = [];
  let resolveSelection!: () => void;
  const pending = new Promise<void>((resolve) => { resolveSelection = resolve; });
  class Audio {
    state = "running";
    destination = {};
    currentTime = 0;
    createGain() { return { gain: { value: 0, setTargetAtTime() {} }, connect() {}, disconnect() {} }; }
    async decodeAudioData(bytes: ArrayBuffer) { return new TextDecoder().decode(bytes); }
    createBufferSource() {
      return {
        buffer: "",
        playbackRate: { value: 1 },
        level: 0,
        connect(node: GainNode) { this.level = node.gain.value; },
        disconnect() {},
        stop() { stopped.push(this.buffer); },
        start() {
          played.push(this.buffer);
          levels.push([this.playbackRate.value, this.level]);
        },
      };
    }
    async close() { this.state = "closed"; }
  }
  const mocks = {
    window: new EventTarget(),
    document: doc,
    AudioContext: Audio,
    fetch: async (url: string) => {
      requests.push(url);
      if (url.endsWith("selection.wav")) await pending;
      return new Response(url);
    },
  };
  const saved = Object.keys(mocks).map((key) => [key, global[key]] as const);
  Object.assign(global, mocks);
  const engine = createInterfaceAudio();
  try {
    await engine.play("select");
    expect(requests).toHaveLength(0);
    engine.setGain(0.15);
    const earlier = engine.play("select");
    await engine.play("menu");
    resolveSelection();
    await earlier;
    expect(played).toEqual(["/effects/menu-open.wav"]);
    await engine.play("select");
    expect(played[1]).toBe("/effects/selection.wav");
    expect(requests).toHaveLength(2);
    const muting = engine.play("menu");
    engine.setGain(0);
    await muting;
    engine.setGain(0.15);
    doc.hidden = true;
    doc.dispatchEvent(new Event("visibilitychange"));
    await engine.play("select");
    await engine.playPack("unseal");
    expect(played).toHaveLength(2);
    doc.hidden = false;
    doc.dispatchEvent(new Event("visibilitychange"));
    engine.setGain(0.15, true);
    expect(requests.slice(2)).toEqual(["/effects/unseal.wav", "/effects/reveal.wav"]);
    const skipped = engine.playPack("unseal");
    engine.stopPack();
    await skipped;
    await engine.playPack("unseal");
    await engine.playPack("reveal");
    await engine.playPack("revealAll");
    engine.setGain(0);
    await engine.playPack("reveal");
    expect(requests).toHaveLength(4);
    expect(played.slice(2)).toEqual(["/effects/unseal.wav", "/effects/reveal.wav", "/effects/reveal.wav"]);
    expect(levels.slice(2)).toEqual([[1, 1], [1, 1], [0.84, 1.07]]);
    expect(stopped).toEqual(played.slice(2));
  } finally {
    engine.close();
    for (const [key, value] of saved) {
      if (value === undefined) delete global[key];
      else global[key] = value;
    }
  }
});
