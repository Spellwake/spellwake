import { describe, expect, test } from "bun:test";
import * as THREE from "three";
import { strikeVoices } from "../combat-motion";
import { MovementLifecycleBus } from "../physical-zone-travel";
import { SceneVfxManager, type ImpactSeam, type SceneEffectEvent } from "../vfx";
import {
  CARD_MOTION_PROFILES,
  createCardSpaceRig,
  reparentCardPreservingWorldPose,
  springOmegaForProfile,
  stepCriticallyDampedSpringVec3,
} from "./index";
import {
  MAX_BATCH_DEPARTURE_VFX,
  MAX_BATCH_DEPARTURE_VOICES,
  MAX_DRAW_POLYPHONY,
  MAX_TAP_POLYPHONY,
  MovementLifecycleFxCoordinator,
  type LifecycleAudioCue,
  type LifecycleVfxSink,
} from "./lifecycle-fx";

function advanceUntilSettled(
  vfx: SceneVfxManager,
  maxSeconds = 4,
  dt = 0.04,
): number {
  let elapsed = 0;
  while (vfx.hasActive && elapsed < maxSeconds) {
    vfx.step(dt);
    elapsed += dt;
  }
  return elapsed;
}

function createRecordingSink(): {
  vfxEvents: SceneEffectEvent[];
  impactSeams: ImpactSeam[];
  impulses: Array<{ strength: number; duration: number; delaySec: number }>;
  audioCues: LifecycleAudioCue[];
  sink: LifecycleVfxSink;
} {
  const vfxEvents: SceneEffectEvent[] = [];
  const impactSeams: ImpactSeam[] = [];
  const impulses: Array<{ strength: number; duration: number; delaySec: number }> = [];
  const audioCues: LifecycleAudioCue[] = [];
  return {
    vfxEvents,
    impactSeams,
    impulses,
    audioCues,
    sink: {
      trigger(event) {
        vfxEvents.push(event);
        return true;
      },
      impact(seam) {
        impactSeams.push(seam);
        return true;
      },
    },
  };
}

describe("MovementLifecycleFxCoordinator", () => {
  test("eight attackers keep all impacts but play three swish/hit pairs and one return", () => {
    const bus = new MovementLifecycleBus();
    const rec = createRecordingSink();
    let clock = 0;
    const fx = new MovementLifecycleFxCoordinator({
      vfx: rec.sink,
      onAudioCue: cue => rec.audioCues.push(cue),
      nowMs: () => clock,
    });
    fx.attach(bus);
    const powers = [1, 5, 2, 3, 1, 1, 1, 1];
    const voices = strikeVoices(powers, false);
    for (const phase of ["leave", "impact", "settle"] as const) {
      powers.forEach((power, i) => {
        clock += 60;
        bus.emitQuick({
          phase, reason: "combat-strike", visualId: "vc." + i, actorInstanceId: i + 1,
          fromSpace: "world", toSpace: "world", category: "combat",
          progress: phase === "leave" ? 0 : 1,
          meta: {
            batchIndex: i, batchSize: powers.length, power, accentDelaySec: 0.12,
            strikeVoice: phase === "settle" ? (i === 7 ? 0 : null) : voices[i],
            worldPos: { x: i, z: 2 },
          },
        });
      });
    }
    expect(rec.vfxEvents.filter(event => event.kind === "combat-strike")).toHaveLength(8);
    expect(rec.audioCues.map(cue => cue.kind)).toEqual([
      "combat-swish", "combat-swish", "combat-swish",
      "combat-strike", "combat-strike", "combat-strike", "combat-return",
    ]);
    expect(rec.audioCues.filter(cue => cue.kind === "combat-strike").map(cue => cue.power))
      .toEqual([5, 3, 1]);
  });

  test("maps all 9 movement lifecycle event categories to restrained VFX and realistic physical audio", () => {
    let clockMs = 1000;
    const bus = new MovementLifecycleBus();
    const rec = createRecordingSink();
    const coordinator = new MovementLifecycleFxCoordinator({
      vfx: rec.sink,
      cameraImpulse: {
        onCameraImpulse(strength, duration, delaySec = 0) {
          rec.impulses.push({ strength, duration, delaySec });
        },
      },
      onAudioCue: (cue) => rec.audioCues.push(cue),
      getTableCenter: () => ({ x: 0, z: 0 }),
      nowMs: () => clockMs,
    });
    coordinator.attach(bus);

    // 1. Draw: sleeve slide on `leave`, soft arrival tap on `settle`.
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.1",
      actorInstanceId: 1,
      reason: "draw",
      fromSpace: "world",
      toSpace: "camera",
      progress: 0,
      batchId: "b-draw",
      category: "zone",
      meta: { isViewer: true, batchIndex: 0, batchSize: 1 },
    });
    bus.emitQuick({
      phase: "settle",
      visualId: "vc.1",
      actorInstanceId: 1,
      reason: "draw",
      fromSpace: "world",
      toSpace: "camera",
      progress: 1,
      batchId: "b-draw",
      category: "zone",
      meta: { isViewer: true, batchIndex: 0, batchSize: 1 },
    });
    expect(rec.audioCues.map((c) => c.kind)).toEqual(["draw", "draw-settle"]);

    // 2. Play Land: soft physical tabletop placement contact & subtle settle glow.
    clockMs += 300;
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.2",
      actorInstanceId: 2,
      reason: "zone-change",
      fromSpace: "camera",
      toSpace: "world",
      progress: 0.9,
      batchId: "b-land",
      category: "zone",
      meta: {
        isLand: true,
        isPermanent: true,
        isViewer: true,
        colorHex: 0x68cc84,
        worldPos: { x: -2.4, z: 3.1 },
      },
    });
    expect(rec.audioCues.at(-1)).toMatchObject({ kind: "play", isLand: true, tier: "subtle" });
    expect(rec.vfxEvents.at(-1)).toMatchObject({
      kind: "card-play",
      at: { x: -2.4, z: 3.1 },
      impactTier: "subtle",
    });

    // 3. Tap / Untap: crisp short pivot synchronized to rotation.
    clockMs += 300;
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.2",
      actorInstanceId: 2,
      reason: "tap",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      batchId: "b-tap",
      category: "battlefield-state",
      meta: { isLand: true, isViewer: true, colorHex: 0x68cc84, worldPos: { x: -2.4, z: 3.1 } },
    });
    clockMs += 300;
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.2",
      actorInstanceId: 2,
      reason: "untap",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      batchId: "b-untap",
      category: "battlefield-state",
      meta: { isLand: true, isViewer: true, worldPos: { x: -2.4, z: 3.1 } },
    });
    expect(rec.audioCues.slice(-2).map((c) => c.kind)).toEqual(["tap", "untap"]);
    expect(rec.vfxEvents.at(-1)).toMatchObject({ kind: "mana-tap", at: { x: -2.4, z: 3.1 } });

    // 4. Cast: physical card release on `cast-announce`, color-attuned stack commit on `cast-commit`.
    clockMs += 300;
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.3",
      actorInstanceId: 3,
      reason: "cast-announce",
      fromSpace: "camera",
      toSpace: "foreground",
      progress: 0,
      category: "stack",
      meta: { isViewer: true, colorHex: 0xf2734f },
    });
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.3",
      actorInstanceId: 3,
      reason: "cast-commit",
      fromSpace: "foreground",
      toSpace: "foreground",
      progress: 1,
      category: "stack",
      meta: {
        isViewer: true,
        isAbility: false,
        colorHex: 0xf2734f,
        originPos: { x: 0, z: 5 },
        worldPos: { x: 0, z: 0 },
      },
    });
    expect(rec.audioCues.slice(-2).map((c) => c.kind)).toEqual(["cast-release", "spell-cast"]);
    expect(rec.vfxEvents.at(-1)).toMatchObject({
      kind: "spell-cast",
      from: { x: 0, z: 5 },
      to: { x: 0, z: 0 },
      colorHex: 0xf2734f,
    });

    clockMs += 300;
    const beforePermanent = rec.audioCues.length;
    for (const phase of ["leave", "impact", "settle"] as const) {
      bus.emitQuick({
        phase, visualId: "vc.permanent", actorInstanceId: 23, reason: "resolve-permanent",
        fromSpace: "foreground", toSpace: "world", progress: phase === "leave" ? 0 : 1,
        meta: { isLand: false, worldPos: { x: 3, z: 1 } },
      });
      clockMs += 180;
    }
    expect(rec.audioCues.slice(beforePermanent).map(cue => cue.kind)).toEqual(["stack-resolve", "play"]);

    // 5. Resolve / Counter / Exile at exact authoritative destination coordinates.
    clockMs += 300;
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.3",
      actorInstanceId: 3,
      reason: "resolve-spell",
      fromSpace: "foreground",
      toSpace: "world",
      progress: 0.92,
      batchId: "b-res",
      category: "zone",
      meta: { colorHex: 0xf2734f, worldPos: { x: 6.2, z: 4.4 } },
    });
    expect(rec.vfxEvents.at(-1)).toMatchObject({ kind: "stack-resolve", at: { x: 6.2, z: 4.4 } });
    expect(rec.audioCues.at(-1)).toMatchObject({ kind: "stack-resolve" });

    clockMs += 300;
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.4",
      actorInstanceId: 4,
      reason: "counter",
      fromSpace: "foreground",
      toSpace: "world",
      progress: 0.9,
      batchId: "b-ctr",
      category: "stack",
      meta: { worldPos: { x: -5.1, z: -3.8 } },
    });
    expect(rec.vfxEvents.at(-1)).toMatchObject({ kind: "counterspell", at: { x: -5.1, z: -3.8 } });
    expect(rec.audioCues.at(-1)).toMatchObject({ kind: "counterspell" });

    clockMs += 300;
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.5",
      actorInstanceId: 5,
      reason: "exile",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      batchId: "b-ex",
      category: "zone",
      meta: { departureKind: "burn", worldPos: { x: 3.3, z: -2.2 } },
    });
    expect(rec.vfxEvents.at(-1)).toMatchObject({ kind: "card-exile", at: { x: 3.3, z: -2.2 } });
    expect(rec.audioCues.at(-1)).toMatchObject({ kind: "departure", departureKind: "burn", isBoardWipe: false });

    // 6. Combat: declare attacker, declare blocker, lunge swish + exact contact seam impact + return.
    clockMs += 300;
    const beforeSelection = rec.audioCues.length;
    for (const reason of ["declare-attacker", "declare-blocker"]) {
      for (let i = 0; i < 3; i++) {
        clockMs += 250;
        bus.emitQuick({
          phase: "pickup", visualId: "rotated-" + i, actorInstanceId: 6, reason,
          fromSpace: "world", toSpace: "world", progress: 0, category: "combat",
        });
      }
    }
    expect(rec.audioCues).toHaveLength(beforeSelection);
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.6",
      actorInstanceId: 6,
      reason: "declare-attacker",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      category: "combat",
    });
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.7",
      actorInstanceId: 7,
      reason: "declare-blocker",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      category: "combat",
    });
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.6",
      actorInstanceId: 6,
      reason: "combat-strike",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      category: "combat",
      meta: { power: 5, batchIndex: 0, batchSize: 1, accentDelaySec: 0.14 },
    });
    const seam: ImpactSeam = {
      at: { x: 1, y: 0.25, z: -1 },
      dir: { x: 0, z: -1 },
      span: 1.8,
      flash: 0.85,
      sparks: 12,
    };
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.6",
      actorInstanceId: 6,
      reason: "combat-strike",
      fromSpace: "world",
      toSpace: "world",
      progress: 0.9,
      category: "combat",
      meta: { power: 5, batchIndex: 0, batchSize: 1, targetIsSeat: false, impactSeam: seam },
    });
    bus.emitQuick({
      phase: "settle",
      visualId: "vc.6",
      actorInstanceId: 6,
      reason: "remove-from-combat",
      fromSpace: "world",
      toSpace: "world",
      progress: 1,
      category: "combat",
    });
    expect(rec.audioCues.slice(-5).map((c) => c.kind)).toEqual([
      "attack-declare",
      "block-declare",
      "combat-swish",
      "combat-strike",
      "combat-return",
    ]);
    expect(rec.impactSeams).toHaveLength(1);
    expect(rec.impactSeams[0]).toEqual(seam);

    // 7. Destroy / Sacrifice single departure.
    clockMs += 300;
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.8",
      actorInstanceId: 8,
      reason: "sacrifice",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      batchId: "b-sac",
      category: "zone",
      meta: { departureKind: "rip", worldPos: { x: -1.5, z: 1.5 }, impactTier: "standard" },
    });
    expect(rec.vfxEvents.at(-1)).toMatchObject({ kind: "card-destroy", at: { x: -1.5, z: 1.5 } });
    expect(rec.audioCues.at(-1)).toMatchObject({ kind: "departure", departureKind: "rip", isBoardWipe: false });

    // 8. Shuffle & Opening Deal / Mulligans.
    clockMs += 600;
    bus.emitQuick({
      phase: "pickup",
      visualId: "seat-a:library",
      actorInstanceId: 9,
      reason: "shuffle",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      category: "hidden",
    });
    for (let i = 0; i < 7; i++) {
      bus.emitQuick({
        phase: "pickup",
        visualId: `vc.open.${i}`,
        actorInstanceId: 20 + i,
        reason: "opening-deal",
        fromSpace: "world",
        toSpace: "foreground",
        progress: 0,
        batchId: "opening:seat-a",
        category: "zone",
        meta: { batchIndex: i, batchSize: 7, isViewer: true },
      });
    }
    const openingDraws = rec.audioCues.filter((c) => c.kind === "draw").slice(1);
    expect(openingDraws).toHaveLength(MAX_DRAW_POLYPHONY);
    expect(rec.audioCues.some((c) => c.kind === "shuffle")).toBe(true);

    // 9. Pile Expand/Collapse & Physical Inspection.
    clockMs += 400;
    bus.emitQuick({
      phase: "leave",
      visualId: "seat-a:graveyard",
      actorInstanceId: 0,
      reason: "pile-expand",
      fromSpace: "world",
      toSpace: "foreground",
      progress: 0,
      meta: { pileKind: "graveyard", batchSize: 6 },
    });
    bus.emitQuick({
      phase: "pickup",
      visualId: "vc.gy.1",
      actorInstanceId: 30,
      reason: "inspect-enter",
      fromSpace: "foreground",
      toSpace: "foreground",
      progress: 0,
    });
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.gy.1",
      actorInstanceId: 30,
      reason: "inspect-return",
      fromSpace: "foreground",
      toSpace: "foreground",
      progress: 0,
    });
    bus.emitQuick({
      phase: "leave",
      visualId: "seat-a:graveyard",
      actorInstanceId: 0,
      reason: "pile-collapse",
      fromSpace: "foreground",
      toSpace: "world",
      progress: 0,
      meta: { pileKind: "graveyard", batchSize: 6 },
    });
    expect(rec.audioCues.slice(-4).map((c) => c.kind)).toEqual([
      "pile-expand",
      "inspect-enter",
      "inspect-return",
      "pile-collapse",
    ]);

    coordinator.dispose();
  });

  test("caps polyphony and staggers coordinated batchId board wipes (8+ creatures) and 5+ land taps", () => {
    let clockMs = 5000;
    const bus = new MovementLifecycleBus();
    const rec = createRecordingSink();
    const coordinator = new MovementLifecycleFxCoordinator({
      vfx: rec.sink,
      cameraImpulse: {
        onCameraImpulse(strength, duration, delaySec = 0) {
          rec.impulses.push({ strength, duration, delaySec });
        },
      },
      onAudioCue: (cue) => rec.audioCues.push(cue),
      nowMs: () => clockMs,
    });
    coordinator.attach(bus);

    // Tap 7 lands together -> capped at MAX_TAP_POLYPHONY (3) voices with staggered delays.
    for (let i = 0; i < 7; i++) {
      bus.emitQuick({
        phase: "leave",
        visualId: `vc.land.${i}`,
        actorInstanceId: 100 + i,
        reason: "tap",
        fromSpace: "world",
        toSpace: "world",
        progress: 0,
        batchId: "batch-mana-7",
        category: "battlefield-state",
        meta: {
          isLand: true,
          isViewer: true,
          colorHex: 0x68cc84,
          worldPos: { x: -4 + i, z: 4 },
          batchIndex: i,
          batchSize: 7,
        },
      });
    }
    const tapCues = rec.audioCues.filter((c) => c.kind === "tap");
    expect(tapCues).toHaveLength(MAX_TAP_POLYPHONY);
    expect(tapCues.map((c) => c.delaySec)).toEqual([0, 0.036, 0.072]);
    expect(rec.vfxEvents.filter((e) => e.kind === "mana-tap")).toHaveLength(MAX_TAP_POLYPHONY);

    // Sweeping 14 creatures in one Wrath of God batchId -> capped at 6 audio voices, 12 VFX blooms, 1 camera impulse!
    clockMs += 500;
    rec.audioCues.length = 0;
    rec.vfxEvents.length = 0;
    rec.impulses.length = 0;
    for (let i = 0; i < 14; i++) {
      bus.emitQuick({
        phase: "leave",
        visualId: `vc.wipe.${i}`,
        actorInstanceId: 200 + i,
        reason: "destroy",
        fromSpace: "world",
        toSpace: "world",
        progress: 0,
        batchId: "batch-wrath-14",
        category: "zone",
        meta: {
          departureKind: "rip",
          batchIndex: i,
          batchSize: 14,
          accentDelaySec: 0.16,
          worldPos: { x: -6 + i, z: (i % 2 === 0 ? 1 : -1) * 2 },
        },
      });
    }
    expect(rec.audioCues).toHaveLength(MAX_BATCH_DEPARTURE_VOICES);
    expect(rec.audioCues.every((c) => c.kind === "departure" && c.isBoardWipe && c.batchSize === 14)).toBe(true);
    expect(rec.vfxEvents).toHaveLength(MAX_BATCH_DEPARTURE_VFX);
    expect(rec.impulses).toHaveLength(1);

    // Out-of-order board-wipe fire (indices 13..0 firing backwards) must still emit
    // compact voice indices 0..5 so downstream departure audio caps never drop voices.
    clockMs += 500;
    rec.audioCues.length = 0;
    for (let i = 13; i >= 0; i--) {
      bus.emitQuick({
        phase: "leave",
        visualId: `vc.wipe-rev.${i}`,
        actorInstanceId: 300 + i,
        reason: "destroy",
        fromSpace: "world",
        toSpace: "world",
        progress: 0,
        batchId: "batch-wrath-reverse-14",
        category: "zone",
        meta: {
          departureKind: "rip",
          batchIndex: i,
          batchSize: 14,
          accentDelaySec: 0.16,
          worldPos: { x: -6 + i, z: 0 },
        },
      });
    }
    expect(rec.audioCues).toHaveLength(MAX_BATCH_DEPARTURE_VOICES);
    expect(rec.audioCues.map((c) => (c.kind === "departure" ? c.batchIndex : -1))).toEqual([
      0, 1, 2, 3, 4, 5,
    ]);

    coordinator.dispose();
  });

  test("strictly suppresses firing on replay-seek, snapshot-reset, reducedMotion, and muted audio", () => {
    const bus = new MovementLifecycleBus();
    const rec = createRecordingSink();
    const coordinator = new MovementLifecycleFxCoordinator({
      vfx: rec.sink,
      cameraImpulse: {
        onCameraImpulse(strength, duration, delaySec = 0) {
          rec.impulses.push({ strength, duration, delaySec });
        },
      },
      onAudioCue: (cue) => rec.audioCues.push(cue),
    });
    coordinator.attach(bus);

    // 1. replay-seek & snapshot-reset MUST fire ZERO VFX and ZERO audio.
    for (const mode of ["replay-seek", "snapshot-reset"] as const) {
      bus.emitQuick({
        phase: "leave",
        visualId: "vc.1",
        actorInstanceId: 1,
        reason: "destroy",
        fromSpace: "world",
        toSpace: "world",
        progress: 0,
        batchId: `b-${mode}`,
        meta: { continuityMode: mode, batchSize: 4, worldPos: { x: 0, z: 0 } },
      });
      bus.emitQuick({
        phase: "impact",
        visualId: "vc.2",
        actorInstanceId: 2,
        reason: "resolve-permanent",
        fromSpace: "foreground",
        toSpace: "world",
        progress: 1,
        meta: { continuityMode: mode, worldPos: { x: 1, z: 1 } },
      });
    }
    expect(rec.vfxEvents).toHaveLength(0);
    expect(rec.audioCues).toHaveLength(0);
    expect(rec.impulses).toHaveLength(0);

    // 2. Suppressed hydration window fires ZERO VFX and ZERO audio.
    coordinator.setSuppressed(true);
    bus.emitQuick({
      phase: "leave",
      visualId: "vc.3",
      actorInstanceId: 3,
      reason: "draw",
      fromSpace: "world",
      toSpace: "camera",
      progress: 0,
      meta: { isViewer: true },
    });
    expect(rec.audioCues).toHaveLength(0);
    coordinator.setSuppressed(false);

    // 3. reducedMotion suppresses ALL VFX bursts, impact seams, and camera impulses while keeping audio alive.
    coordinator.configure({ reducedMotion: true, vfxEnabled: true, audioEnabled: true });
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.4",
      actorInstanceId: 4,
      reason: "counter",
      fromSpace: "foreground",
      toSpace: "world",
      progress: 1,
      meta: { worldPos: { x: 0, z: 0 } },
    });
    expect(rec.vfxEvents).toHaveLength(0);
    expect(rec.impulses).toHaveLength(0);
    expect(rec.audioCues).toHaveLength(1);
    expect(rec.audioCues[0]!.kind).toBe("counterspell");

    // 4. Muted audio (`audioEnabled: false`) suppresses ALL audio cues.
    rec.audioCues.length = 0;
    coordinator.configure({ reducedMotion: false, vfxEnabled: true, audioEnabled: false });
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.5",
      actorInstanceId: 5,
      reason: "resolve-permanent",
      fromSpace: "foreground",
      toSpace: "world",
      progress: 1,
      meta: { isLand: true, worldPos: { x: 2, z: 2 } },
    });
    expect(rec.audioCues).toHaveLength(0);
    expect(rec.vfxEvents).toHaveLength(1);

    coordinator.dispose();
  });

  test("movement runtime operates identically with FX disabled or subscriber throwing", () => {
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(40, 16 / 9, 0.1, 100);
    camera.position.set(0, 14, 14);
    camera.lookAt(0, 0, 0);
    scene.add(camera);

    const spaces = createCardSpaceRig({ scene, camera });
    const bus = new MovementLifecycleBus();
    const coordinator = new MovementLifecycleFxCoordinator({
      vfx: null,
      vfxEnabled: false,
      audioEnabled: false,
    });
    coordinator.attach(bus);
    // Also attach a throwing listener to prove physics isolation.
    bus.onLifecycle(() => {
      throw new Error("Simulated FX subscriber failure");
    });

    const cardGroup = new THREE.Group();
    cardGroup.position.set(0, -1, -3);
    spaces.camera.add(cardGroup);
    const posVel = new THREE.Vector3();

    spaces.updateMatrices();
    reparentCardPreservingWorldPose(cardGroup, "camera", "world", spaces);
    bus.emitQuick({
      phase: "pickup",
      visualId: "vc.independent",
      actorInstanceId: 1,
      reason: "resolve-permanent",
      fromSpace: "camera",
      toSpace: "world",
      progress: 0,
    });

    const target = new THREE.Vector3(3, 0.2, 1);
    const omega = springOmegaForProfile(CARD_MOTION_PROFILES.stackToDestination);
    let settled = false;
    for (let i = 0; i < 120; i++) {
      if (stepCriticallyDampedSpringVec3(cardGroup.position, target, posVel, omega, 1 / 60).settled) {
        settled = true;
        break;
      }
    }
    bus.emitQuick({
      phase: "settle",
      visualId: "vc.independent",
      actorInstanceId: 1,
      reason: "resolve-permanent",
      fromSpace: "camera",
      toSpace: "world",
      progress: 1,
    });
    expect(settled).toBe(true);
    expect(cardGroup.parent).toBe(spaces.world);
    expect(cardGroup.position.distanceTo(target)).toBeLessThan(0.01);

    coordinator.dispose();
    bus.clear();
    spaces.dispose();
  });

  test("50-cycle VFX & lifecycle soak leaks zero WebGL geometries, materials, or textures", () => {
    let clockMs = 1000;
    const bus = new MovementLifecycleBus();
    const vfx = new SceneVfxManager();
    const audioCues: LifecycleAudioCue[] = [];
    const coordinator = new MovementLifecycleFxCoordinator({
      vfx,
      onAudioCue: (cue) => audioCues.push(cue),
      nowMs: () => clockMs,
    });
    coordinator.attach(bus);

    const runCycle = (cycle: number) => {
      clockMs += 1000;
      // Draw
      bus.emitQuick({
        phase: "leave",
        visualId: `vc.c${cycle}.draw`,
        actorInstanceId: 1,
        reason: "draw",
        fromSpace: "world",
        toSpace: "camera",
        progress: 0,
        batchId: `draw:${cycle}`,
        meta: { isViewer: true },
      });
      bus.emitQuick({
        phase: "settle",
        visualId: `vc.c${cycle}.draw`,
        actorInstanceId: 1,
        reason: "draw",
        fromSpace: "world",
        toSpace: "camera",
        progress: 1,
        batchId: `draw:${cycle}`,
        meta: { isViewer: true },
      });
      // Land play
      bus.emitQuick({
        phase: "impact",
        visualId: `vc.c${cycle}.land`,
        actorInstanceId: 2,
        reason: "zone-change",
        fromSpace: "camera",
        toSpace: "world",
        progress: 1,
        batchId: `land:${cycle}`,
        meta: { isLand: true, worldPos: { x: -2, z: 3 }, colorHex: 0x68cc84 },
      });
      // 6-land tap burst
      for (let i = 0; i < 6; i++) {
        bus.emitQuick({
          phase: "leave",
          visualId: `vc.c${cycle}.tap.${i}`,
          actorInstanceId: 10 + i,
          reason: "tap",
          fromSpace: "world",
          toSpace: "world",
          progress: 0,
          batchId: `tap:${cycle}`,
          meta: { isLand: true, worldPos: { x: -3 + i, z: 4 }, batchIndex: i, batchSize: 6 },
        });
      }
      // Spell cast + counterspell
      bus.emitQuick({
        phase: "impact",
        visualId: `vc.c${cycle}.spell`,
        actorInstanceId: 20,
        reason: "cast-commit",
        fromSpace: "foreground",
        toSpace: "foreground",
        progress: 1,
        meta: { colorHex: 0x6bc4ff, originPos: { x: 0, z: 5 }, worldPos: { x: 0, z: 0 } },
      });
      bus.emitQuick({
        phase: "impact",
        visualId: `vc.c${cycle}.spell`,
        actorInstanceId: 20,
        reason: "counter",
        fromSpace: "foreground",
        toSpace: "world",
        progress: 1,
        meta: { worldPos: { x: 4, z: 3 } },
      });
      // Combat strike seam impact
      bus.emitQuick({
        phase: "impact",
        visualId: `vc.c${cycle}.atk`,
        actorInstanceId: 30,
        reason: "combat-strike",
        fromSpace: "world",
        toSpace: "world",
        progress: 0.9,
        meta: {
          power: 5,
          batchIndex: 0,
          batchSize: 1,
          impactSeam: {
            at: { x: 0, y: 0.25, z: -1 },
            dir: { x: 0, z: -1 },
            span: 2,
            flash: 0.8,
            sparks: 10,
          },
        },
      });
      // 8-creature board wipe
      for (let i = 0; i < 8; i++) {
        bus.emitQuick({
          phase: "leave",
          visualId: `vc.c${cycle}.wipe.${i}`,
          actorInstanceId: 40 + i,
          reason: "destroy",
          fromSpace: "world",
          toSpace: "world",
          progress: 0,
          batchId: `wipe:${cycle}`,
          meta: {
            departureKind: "rip",
            batchIndex: i,
            batchSize: 8,
            worldPos: { x: -3.5 + i, z: 0 },
          },
        });
      }
      // Shuffle, pile expand/collapse, inspect
      bus.emitQuick({
        phase: "pickup",
        visualId: "seat-a:library",
        actorInstanceId: 50,
        reason: "shuffle",
        fromSpace: "world",
        toSpace: "world",
        progress: 0,
      });
      bus.emitQuick({
        phase: "leave",
        visualId: "seat-a:graveyard",
        actorInstanceId: 0,
        reason: "pile-expand",
        fromSpace: "world",
        toSpace: "foreground",
        progress: 0,
        meta: { pileKind: "graveyard" },
      });
      bus.emitQuick({
        phase: "pickup",
        visualId: "vc.inspect",
        actorInstanceId: 51,
        reason: "inspect-enter",
        fromSpace: "foreground",
        toSpace: "foreground",
        progress: 0,
      });
      bus.emitQuick({
        phase: "leave",
        visualId: "vc.inspect",
        actorInstanceId: 51,
        reason: "inspect-return",
        fromSpace: "foreground",
        toSpace: "foreground",
        progress: 0,
      });
      bus.emitQuick({
        phase: "leave",
        visualId: "seat-a:graveyard",
        actorInstanceId: 0,
        reason: "pile-collapse",
        fromSpace: "foreground",
        toSpace: "world",
        progress: 0,
        meta: { pileKind: "graveyard" },
      });

      advanceUntilSettled(vfx, 4, 0.04);
    };

    // Warm up pools over 3 full cycles.
    for (let i = 0; i < 3; i++) runCycle(i);
    const warmup = vfx.getDiagnostics();
    expect(warmup.activeEffects).toBe(0);
    expect(warmup.activeFlashes).toBe(0);
    expect(warmup.groupChildren).toBe(0);

    // 50-cycle soak: zero post-warmup resource growth (`geo: 0, mat: 0, tex: 0`)!
    for (let i = 3; i < 53; i++) runCycle(i);
    const afterSoak = vfx.getDiagnostics();
    expect(afterSoak.activeEffects).toBe(0);
    expect(afterSoak.activeFlashes).toBe(0);
    expect(afterSoak.groupChildren).toBe(0);
    expect(afterSoak.allocatedGeometries - warmup.allocatedGeometries).toBeLessThanOrEqual(0);
    expect(afterSoak.allocatedMaterials - warmup.allocatedMaterials).toBeLessThanOrEqual(0);
    expect(afterSoak.allocatedTextures - warmup.allocatedTextures).toBeLessThanOrEqual(0);
    expect(afterSoak.liveGeometries).toBe(warmup.liveGeometries);
    expect(afterSoak.liveMaterials).toBe(warmup.liveMaterials);
    expect(afterSoak.liveTextures).toBe(warmup.liveTextures);
    expect(audioCues.length).toBeGreaterThan(50 * 10);

    coordinator.dispose();
    vfx.dispose();
    const afterDispose = vfx.getDiagnostics();
    expect(afterDispose.disposed).toBe(true);
    expect(afterDispose.liveGeometries).toBe(0);
    expect(afterDispose.liveMaterials).toBe(0);
    expect(afterDispose.liveTextures).toBe(0);
  });
});
