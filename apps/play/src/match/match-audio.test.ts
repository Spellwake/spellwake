import { describe, expect, test } from "bun:test";
import { DEPARTURE_ACCENT, departureSchedule, strikeSchedule } from "@spellwake/game-scene";
import {
  createMatchAudioEngine,
  matchCueVoices,
  MATCH_SAMPLE_URLS,
  SWISH_LEAD_SECONDS,
  TUCK_LAND_SECONDS,
  type MatchSoundCue,
} from "./match-audio";

const fixed = () => 0.5;

describe("createMatchAudioEngine", () => {
  test("falls back cleanly to a silent no-op engine when Web Audio is unavailable", () => {
    const engine = createMatchAudioEngine();
    const cues: MatchSoundCue[] = [
      { kind: "shuffle" },
      { kind: "draw" },
      { kind: "play", tier: "heavy" },
      { kind: "tap", isMana: true },
      { kind: "spell-cast", colorHex: 0x6bc4ff },
      { kind: "combat-strike", power: 6, delay: 0.15 },
      { kind: "board-wipe", variant: "destroy" },
      { kind: "game-end", outcome: "victory" },
    ];
    expect(() => {
      engine.setVolume(0.64);
      for (const cue of cues) engine.play(cue);
      engine.close();
    }).not.toThrow();
  });
});

describe("matchCueVoices", () => {
  test("the strike slap starts exactly on the contact frame", () => {
    const [entry] = strikeSchedule([3]);
    const voices = matchCueVoices({ kind: "combat-strike", power: 3, delay: entry!.contact }, fixed);
    const strike = voices.find((v) => v.sample.startsWith("strike-"))!;
    expect(strike.delay).toBe(entry!.contact);
    // The lift-whip rushes in ahead and peaks on the hit.
    const swish = voices.find((v) => v.sample === "swish")!;
    expect(swish.delay).toBeCloseTo(entry!.contact - SWISH_LEAD_SECONDS);
  });

  test("power picks a light, medium or heavy take", () => {
    const sample = (power: number) =>
      matchCueVoices({ kind: "combat-strike", power, delay: 0.5 }, fixed).at(-1)!.sample;
    expect(sample(1)).toBe("strike-light-1");
    expect(sample(2)).toBe("strike-light-1");
    expect(sample(3)).toBe("strike-medium-1");
    expect(sample(4)).toBe("strike-medium-1");
    expect(sample(5)).toBe("strike-heavy-1");
    expect(sample(11)).toBe("strike-heavy-1");
  });

  test("a wave alternates takes and spreads pitch so stacked hits never phase", () => {
    const wave = [0, 1, 2].map((index) =>
      matchCueVoices({ kind: "combat-strike", power: 4, delay: 0.6, index }, fixed).at(-1)!,
    );
    expect(wave.map((v) => v.sample)).toEqual(["strike-medium-1", "strike-medium-2", "strike-medium-1"]);
    expect(new Set(wave.map((v) => v.rate.toFixed(3))).size).toBe(3);
  });

  test("seat strikes land a touch harder than creature strikes", () => {
    const creature = matchCueVoices({ kind: "combat-strike", power: 5, delay: 0.5 }, fixed).at(-1)!;
    const seat = matchCueVoices({ kind: "combat-strike", power: 5, delay: 0.5, seat: true }, fixed).at(-1)!;
    expect(seat.gain).toBeGreaterThan(creature.gain);
  });

  test("every gameplay cue maps to its dedicated grounded sample with no silent gaps", () => {
    expect(matchCueVoices({ kind: "spell-cast" }, fixed).map((v) => v.sample)).toEqual(["spell-cast"]);
    expect(matchCueVoices({ kind: "stack-resolve" }, fixed).map((v) => v.sample)).toEqual(["stack-resolve"]);
    expect(matchCueVoices({ kind: "counterspell" }, fixed).map((v) => v.sample)).toEqual(["counterspell"]);
    expect(matchCueVoices({ kind: "attack-declare" }, fixed).map((v) => v.sample)).toEqual(["attack-declare"]);
    expect(matchCueVoices({ kind: "damage-hit", amount: 6 }, fixed).map((v) => v.sample)).toEqual(["damage-hit"]);
    expect(matchCueVoices({ kind: "life-gain", amount: 3 }, fixed).map((v) => v.sample)).toEqual(["life-gain"]);
    expect(matchCueVoices({ kind: "turn-start", isViewer: true }, fixed).map((v) => v.sample)).toEqual(["turn-start"]);
    expect(matchCueVoices({ kind: "dice-roll" }, fixed).map((v) => v.sample)).toEqual(["dice-roll"]);
    expect(matchCueVoices({ kind: "coin-flip" }, fixed)).toEqual([]);
    expect(matchCueVoices({ kind: "game-end", outcome: "victory" }, fixed).map((v) => v.sample)).toEqual(["victory"]);
    expect(matchCueVoices({ kind: "game-end", outcome: "defeat" }, fixed).map((v) => v.sample)).toEqual(["defeat"]);
    expect(matchCueVoices({ kind: "play" }, fixed).map((v) => v.sample)).toEqual(["play"]);

    // Viewer turn-start reads clearer than opponent turn-start; abilities stay subtler than full spells.
    const [viewerTurn] = matchCueVoices({ kind: "turn-start", isViewer: true }, fixed);
    const [oppTurn] = matchCueVoices({ kind: "turn-start", isViewer: false }, fixed);
    expect(viewerTurn!.gain).toBeGreaterThan(oppTurn!.gain);
    const [spell] = matchCueVoices({ kind: "spell-cast", isAbility: false }, fixed);
    const [ability] = matchCueVoices({ kind: "spell-cast", isAbility: true }, fixed);
    expect(spell!.gain).toBeGreaterThan(ability!.gain);
  });

  test("departures play real foley takes, never placeholders", () => {
    for (const id of ["rip-1", "rip-2", "burn-1", "burn-2", "bounce", "tuck"] as const) {
      expect(MATCH_SAMPLE_URLS[id]).toMatch(/card-(rip|burn|bounce|tuck)/);
    }
  });

  test("a destroyed card's rip starts on the frame the tear begins", () => {
    const departures = departureSchedule(["rip"]);
    const [rip] = matchCueVoices({ kind: "card-destroy", departures }, fixed);
    expect(rip!.sample).toMatch(/^rip-[12]$/);
    expect(rip!.delay).toBeCloseTo(DEPARTURE_ACCENT.rip);
  });

  test("an exiled card's burn starts on the ignition", () => {
    const [burn] = matchCueVoices({ kind: "card-exile", count: 1 }, fixed);
    expect(burn!.sample).toMatch(/^burn-[12]$/);
    expect(burn!.delay).toBeCloseTo(DEPARTURE_ACCENT.burn - 0.003);
  });

  test("bounce lifts off at once; the tuck's set-down lands on the deck", () => {
    const [bounce] = matchCueVoices({ kind: "card-bounce", count: 1 }, fixed);
    expect(bounce!.sample).toBe("bounce");
    expect(bounce!.delay).toBe(0);
    const [tuck] = matchCueVoices({ kind: "card-tuck", count: 1 }, fixed);
    expect(tuck!.sample).toBe("tuck");
    expect(tuck!.delay + TUCK_LAND_SECONDS).toBeCloseTo(DEPARTURE_ACCENT.library);
  });

  test("a six-card wipe layers alternating takes across the sweep without phasing or piling up", () => {
    const departures = departureSchedule(Array.from({ length: 6 }, () => "rip" as const));
    const voices = matchCueVoices({ kind: "board-wipe", variant: "destroy", departures }, fixed);
    expect(voices.length).toBe(6);
    expect(voices.map((v) => v.sample)).toEqual(["rip-2", "rip-1", "rip-2", "rip-1", "rip-2", "rip-1"]);
    voices.forEach((v, i) => expect(v.delay).toBeCloseTo(departures[i]!.accent));
    expect(voices.at(-1)!.delay - voices[0]!.delay).toBeCloseTo(0.22);
    expect(new Set(voices.map((v) => v.rate.toFixed(3))).size).toBe(6);
    const [single] = matchCueVoices({ kind: "card-destroy", count: 1 }, fixed);
    for (const v of voices) expect(v.gain).toBeLessThan(single!.gain);
  });

  test("a mixed wipe gives every card its own departure sound", () => {
    const departures = departureSchedule(["rip", "burn", "hand", "library"]);
    const voices = matchCueVoices({ kind: "board-wipe", variant: "destroy", departures }, fixed);
    expect(voices.map((v) => v.sample.replace(/-\d$/, ""))).toEqual(["rip", "burn", "bounce", "tuck"]);
  });

  test("Fast Mode tightens the departure foley with the animation", () => {
    const [normal] = matchCueVoices({ kind: "card-destroy", count: 1 }, fixed);
    const [fast] = matchCueVoices({ kind: "card-destroy", count: 1, speed: 0.55 }, fixed);
    expect(fast!.delay).toBeCloseTo(normal!.delay * 0.55);
  });
});
