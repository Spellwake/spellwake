import { describe, expect, test } from "bun:test";
import { playerMovementReasonSchema, type PlayerMovementReason } from "@spellwake/application-contracts";
import {
  DEPARTURE_ACCENT, departureSchedule, strikeSchedule,
  MovementLifecycleBus, MovementLifecycleFxCoordinator, petForId, type MovementLifecycleMetadata,
} from "@spellwake/game-scene";
import {
  createMatchAudioEngine,
  lifecycleCueToMatchSoundCue,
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
      { kind: "draw-settle" },
      { kind: "play", tier: "heavy" },
      { kind: "play", isLand: true, tier: "subtle" },
      { kind: "tap", isMana: true },
      { kind: "untap" },
      { kind: "cast-release" },
      { kind: "spell-cast", colorHex: 0x6bc4ff },
      { kind: "combat-swish", power: 4, delay: 0.05 },
      { kind: "combat-strike", power: 6, delay: 0.15 },
      { kind: "combat-return" },
      { kind: "pile-expand" },
      { kind: "pile-collapse" },
      { kind: "inspect-enter" },
      { kind: "inspect-return" },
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

  test("impactOnly combat-strike emits only the contact hit while combat-swish plays the lead", () => {
    const swish = matchCueVoices({ kind: "combat-swish", power: 5, index: 0, delay: 0.12 }, fixed);
    expect(swish).toHaveLength(1);
    expect(swish[0]!.sample).toBe("swish");
    const hit = matchCueVoices({ kind: "combat-strike", power: 5, index: 0, delay: 0, impactOnly: true }, fixed);
    expect(hit).toHaveLength(1);
    expect(hit[0]!.sample).toBe("strike-heavy-1");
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

  test("draws, placements and committed spells play the authored take once", () => {
    for (const [cue, sample, file, gain] of [
      [{ kind: "draw" }, "draw", "card-draw", 1],
      [{ kind: "play", isLand: true }, "play", "card-place", 1],
      [{ kind: "spell-cast" }, "spell-cast", "spell-cast", 1],
    ] as const) {
      const voices = matchCueVoices(cue, fixed);
      expect(voices).toHaveLength(1);
      expect(voices[0]!.sample).toBe(sample);
      expect(voices[0]!.gain).toBeCloseTo(gain);
      expect(voices[0]!.rate).toBe(1);
      expect(MATCH_SAMPLE_URLS[sample]).toEndWith(`/effects/match/${file}.wav`);
    }
    expect(matchCueVoices({ kind: "draw-settle" }, fixed)).toEqual([]);
    expect(matchCueVoices({ kind: "cast-release" }, fixed)).toEqual([]);
    expect(matchCueVoices({ kind: "spell-cast", isAbility: true }, fixed)[0]!.sample).toBe("ability");
    expect(matchCueVoices({ kind: "inspect-enter" }, fixed)[0]!.sample).toBe("slide");
    expect(matchCueVoices({ kind: "pile-expand" }, fixed)[0]!.sample).toBe("slide");
  });

  test("shares placement and mana tap while keeping untap distinct and inspection subtle", () => {
    const [land] = matchCueVoices({ kind: "play", isLand: true, tier: "subtle" }, fixed);
    const [creature] = matchCueVoices({ kind: "play", isLand: false, tier: "standard" }, fixed);
    const [heavy] = matchCueVoices({ kind: "play", isLand: false, tier: "heavy" }, fixed);
    expect(land).toEqual(creature);
    expect(creature).toEqual(heavy);

    const [tap] = matchCueVoices({ kind: "tap", isMana: true }, fixed);
    const [untap] = matchCueVoices({ kind: "untap" }, fixed);
    expect(tap).toEqual(matchCueVoices({ kind: "tap" })[0]!);
    expect(untap).toMatchObject({ sample: "untap", gain: 1, rate: 1 });

    // Multi-land tap attenuates gain and varies pitch so 5+ lands never clip.
    const [singleTap] = matchCueVoices({ kind: "tap", isMana: true, batchIndex: 0, batchSize: 1 }, fixed);
    const [batchTap] = matchCueVoices({ kind: "tap", isMana: true, batchIndex: 2, batchSize: 6 }, fixed);
    expect(batchTap!.gain).toBeLessThan(singleTap!.gain);
    expect(batchTap!.rate).not.toBe(singleTap!.rate);

    // Subtle tactile cues stay quieter than primary card actions.
    const [drawLeave] = matchCueVoices({ kind: "draw" }, fixed);
    const [pileOpen] = matchCueVoices({ kind: "pile-expand" }, fixed);
    const [pileClose] = matchCueVoices({ kind: "pile-collapse" }, fixed);
    const [inspectIn] = matchCueVoices({ kind: "inspect-enter" }, fixed);
    const [inspectOut] = matchCueVoices({ kind: "inspect-return" }, fixed);
    expect(pileOpen!.gain).toBeLessThan(drawLeave!.gain * 0.6);
    expect(pileClose!.gain).toBeLessThan(pileOpen!.gain);
    expect(inspectIn!.gain).toBeLessThan(pileOpen!.gain);
    expect(inspectOut!.gain).toBeLessThan(land!.gain * 0.5);
  });

  test("gameplay cues retain their dedicated samples and relative levels", () => {
    expect(matchCueVoices({ kind: "spell-cast" }, fixed).map((v) => v.sample)).toEqual(["spell-cast"]);
    expect(matchCueVoices({ kind: "stack-resolve" }, fixed).map((v) => v.sample)).toEqual(["stack-resolve"]);
    expect(matchCueVoices({ kind: "counterspell" }, fixed).map((v) => v.sample)).toEqual(["counterspell"]);
    expect(matchCueVoices({ kind: "attack-declare" }, fixed).map((v) => v.sample)).toEqual(["attack-declare"]);
    expect(matchCueVoices({ kind: "block-declare" }, fixed).map((v) => v.sample)).toEqual(["tap"]);
    expect(matchCueVoices({ kind: "combat-return" }, fixed).map((v) => v.sample)).toEqual(["play"]);
    expect(matchCueVoices({ kind: "damage-hit", amount: 6 }, fixed).map((v) => v.sample)).toEqual(["damage-hit"]);
    expect(matchCueVoices({ kind: "life-gain", amount: 3 }, fixed).map((v) => v.sample)).toEqual(["life-gain"]);
    expect(matchCueVoices({ kind: "turn-start", isViewer: true }, fixed).map((v) => v.sample)).toEqual(["turn-start"]);
    expect(matchCueVoices({ kind: "game-end", outcome: "draw" })[0]!.sample).toBe("match-draw");
    expect(matchCueVoices({ kind: "game-end", outcome: "no-result" })[0]!.sample).toBe("no-result");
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

  test("dice and coins follow the toss, including manual contact", () => {
    for (const [kind, piece, settle] of [
      ["dice-roll", "dice", 0.84], ["coin-flip", "coin", 0.9],
    ] as const) {
      const voices = matchCueVoices(lifecycleCueToMatchSoundCue({ kind, settle }));
      expect(voices.map(v => v.sample)).toEqual([`${piece}-release`, `${piece}-contact`, `${piece}-settle`]);
      expect(voices.map(v => v.delay)).toEqual([0, settle * 0.72, settle]);
      expect(voices.every(v => v.rate === 1 && v.gain === 1)).toBe(true);
    }
    const manual = matchCueVoices({ kind: "dice-roll", delay: 0.1, contact: 0.4, settle: 1.25 });
    expect(manual.map(v => v.delay)).toEqual([0.1, 0.5, 1.35]);
  });

  test("a pet answers a tap softly, under the cards", () => {
    const voices = matchCueVoices({ kind: "pet-react", delay: 0.2 }, fixed);
    expect(voices.map(v => v.sample)).toEqual(["tap", "ability"]);
    expect(voices[0]!.delay).toBe(0.2);
    const [tap] = matchCueVoices({ kind: "tap" }, fixed);
    expect(voices[0]!.gain).toBeLessThan(tap!.gain);
  });

  test("every pet plays its own sound once, at the pitch and length of its animation", () => {
    const names = [
      "wick", "cinder", "rattle", "gilt", "thistle", "hollow", "bracken", "opal", "vesper", "tock", "ouro", "blot",
    ];
    names.forEach((name, i) => {
      const petId = `e0000007-${(i + 1).toString(16).padStart(4, "0")}-4000-8000-000000000001`;
      expect(petForId(petId)).toBeDefined();
      const voices = matchCueVoices({ kind: "pet-react", petId });
      expect(voices.map((v) => [v.sample as string, v.rate, v.delay])).toEqual([[`pet-${name}`, 1, 0]]);
      expect(MATCH_SAMPLE_URLS[voices[0]!.sample]).toEndWith(`/effects/match/pet-${name}.wav`);
      // Trimmed to sit under the cards, never played at full level.
      expect(voices[0]!.gain).toBeLessThan(0.5);
    });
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

  test("the second tear follows the first by 150 ms", () => {
    const [first, second] = matchCueVoices({ kind: "card-destroy", count: 1 }, fixed);
    expect(second!.delay - first!.delay).toBeCloseTo(0.15);
  });

  test("lifecycleCueToMatchSoundCue maps coordinated board-wipe and physical lifecycle cues accurately", () => {
    const wipeCue = lifecycleCueToMatchSoundCue({
      kind: "departure",
      departureKind: "rip",
      isBoardWipe: true,
      variant: "destroy",
      tier: "standard",
      batchIndex: 3,
      batchSize: 10,
      accentDelaySec: 0.16,
    });
    expect(wipeCue.kind).toBe("board-wipe");
    const voices = matchCueVoices(wipeCue, fixed);
    expect(voices).toHaveLength(1);
    expect(voices[0]!.sample).toMatch(/^rip-[12]$/);

    // Voice index >= 6 is safely suppressed by the departure polyphony cap.
    const cappedCue = lifecycleCueToMatchSoundCue({
      kind: "departure",
      departureKind: "rip",
      isBoardWipe: true,
      variant: "destroy",
      tier: "standard",
      batchIndex: 7,
      batchSize: 10,
      accentDelaySec: 0.16,
    });
    expect(matchCueVoices(cappedCue, fixed)).toEqual([]);

    const strikeCue = lifecycleCueToMatchSoundCue({
      kind: "combat-strike",
      power: 4,
      index: 1,
      seat: true,
      delaySec: 0,
    });
    expect(strikeCue).toMatchObject({ kind: "combat-strike", impactOnly: true, seat: true });
  });
});

describe("movement to audible match cues", () => {
  function record(enabled = true) {
    const bus = new MovementLifecycleBus();
    const sounds: string[] = [];
    const fx = new MovementLifecycleFxCoordinator({
      nowMs: () => 1000,
      audioEnabled: enabled,
      reducedMotion: true,
      onAudioCue(cue) {
        const voices = matchCueVoices(lifecycleCueToMatchSoundCue(cue), fixed);
        if (voices.length) {
          for (const voice of voices) {
            expect(MATCH_SAMPLE_URLS[voice.sample]).toBeTruthy();
            expect(voice.gain).toBeGreaterThan(0);
          }
          sounds.push(cue.kind === "card-motion" ? cue.action : cue.kind);
        }
      },
    });
    fx.attach(bus);
    function move(reason: string, meta?: MovementLifecycleMetadata) {
      for (const phase of ["pickup", "leave", "travel", "impact", "settle"] as const) {
        bus.emitQuick({
          reason, phase, progress: 0, visualId: "card", actorInstanceId: 1,
          fromSpace: "world", toSpace: "world", meta,
        });
      }
    }
    return { move, sounds, fx };
  }

  // Cast commit and the physical strike own the two otherwise silent events.
  const expected = {
    draw: ["draw"], "cast-announce": [], "cast-commit": ["spell-cast"],
    "resolve-permanent": ["stack-resolve", "play"], "resolve-spell": ["stack-resolve"],
    counter: ["counterspell"], discard: ["discard"], mill: ["discard"],
    destroy: ["departure"], sacrifice: ["departure"], exile: ["departure"],
    "return-to-hand": ["departure"], reanimate: ["reanimate", "play"], search: ["withdraw"],
    "put-top": ["departure"], "put-bottom": ["departure"], tap: ["tap"], untap: ["untap"],
    transform: ["flip"], "turn-face-up": ["flip"], "turn-face-down": ["flip"],
    "declare-attacker": ["attack-declare"], "declare-blocker": ["block-declare"],
    "combat-damage": [], "remove-from-combat": ["combat-return"],
    "token-created": ["play"], "spell-copy-created": ["spell-cast"], "copy-ceased": ["copy-ceased"],
    attach: ["attach"], detach: ["detach"], "control-change": ["control-change"],
    merge: ["merge"], separate: ["separate"], reveal: ["flip"], conceal: ["flip"],
    shuffle: ["shuffle"], reorder: ["reorder"], "zone-change": ["withdraw"],
  } satisfies Record<PlayerMovementReason, string[]>;

  for (const reason of playerMovementReasonSchema.options) {
    test(reason, () => {
      const { move, sounds } = record();
      move(reason);
      expect(sounds).toEqual(expected[reason]);
    });
  }

  test("battlefield entries, combat contact and local interactions have one owner", () => {
    const { move, sounds, fx } = record();
    move("zone-change", { isLand: true });
    move("combat-strike", { accentDelaySec: 0, power: 6, targetIsSeat: true });
    move("inspect-enter");
    move("inspect-flip");
    move("reveal");
    move("inspect-return");
    move("pile-expand");
    move("decision-return");
    fx.playCardInteraction("target");
    fx.playCardInteraction("target");
    expect(sounds).toEqual([
      "play", "combat-swish", "combat-strike", "combat-return", "inspect-enter", "flip", "inspect-return",
      "pile-expand", "pile-collapse", "target",
    ]);
  });

  test("opening hands, mulligans and pile gestures stay audible without extra landing cues", () => {
    for (const reason of ["opening-deal", "mulligan-draw"]) {
      const { move, sounds } = record();
      move(reason);
      expect(sounds).toEqual(["draw"]);
    }
    for (const reason of ["mulligan-return", "opening-keep", "pile-collapse"]) {
      const { move, sounds } = record();
      move(reason);
      expect(sounds).toEqual(["pile-collapse"]);
    }
  });

  test("generic departures retain their actual animation and mana uses the same tap", () => {
    const { move, sounds, fx } = record();
    const samples: string[] = [];
    fx.onAudioCue(cue => {
      for (const voice of matchCueVoices(lifecycleCueToMatchSoundCue(cue), fixed)) {
        samples.push(voice.sample);
      }
    });
    move("zone-change", { departureKind: "hand" });
    move("zone-change", { departureKind: "burn" });
    move("tap", { isLand: false });
    fx.playCardInteraction("mana");
    expect(sounds).toEqual(["departure", "departure", "tap", "tap"]);
    expect(samples).toEqual(["bounce", "burn-1", "tap", "tap"]);
    expect(matchCueVoices({ kind: "counter-change" }, fixed)[0]?.sample).toBe("play");
  });

  test("muting, replay seeks and initial hydration suppress movement audio", () => {
    const { move, sounds, fx } = record(false);
    for (const reason of playerMovementReasonSchema.options) move(reason);
    fx.playCardInteraction("target");
    fx.configure({ audioEnabled: true });
    fx.resetTracking();
    for (const reason of playerMovementReasonSchema.options) {
      move(reason, { continuityMode: "snapshot-reset" });
      move(reason, { continuityMode: "replay-seek" });
    }
    fx.setSuppressed(true);
    fx.playCardInteraction("target");
    move("inspect-flip");
    expect(sounds).toEqual([]);
  });
});
