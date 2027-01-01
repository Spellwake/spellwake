import { describe, expect, it } from "bun:test";
import { sampleMidLift } from "./card-continuity-sampler";
import {
  evaluateContinuityReport,
  isSoftwareRenderer,
  parseContinuityCliArgs,
  summarizeDistributionMs,
  type CardContinuityReport,
} from "./card-continuity-gates";

function phase0BaselineReport(): CardContinuityReport {
  return {
    viewport: { width: 800, height: 600 },
    renderer: "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device))",
    isSoftwareRenderer: true,
    webgl2ContextsDelta: 1,
    webgl2ContextLost: false,
    handHoverSweep: {
      cardsSwept: 7,
      fullSceneRebuildsDelta: 14,
      hoverFastPathUpdatesDelta: 0,
      actorsCreatedDelta: 0,
      actorsDisposedDelta: 0,
      frameTimesMs: { samples: 28, medianMs: 16.7, p95Ms: 42.1, worstMs: 65.4 },
      inputToRenderLatencyMs: { samples: 7, medianMs: 19.2, p95Ms: 38.4, worstMs: 41.0 },
    },
    midLiftInterruption: {
      handHover: {
        targetHandle: "obj-hand-2",
        actorInstanceIdBefore: 17,
        actorInstanceIdDuring: 17,
        actorInstanceIdAfter: 17,
        materialInstanceIdBefore: 17,
        materialInstanceIdAfter: 17,
        restingY: -1.2,
        midAirY: -1.0,
        firstReverseY: -1.2,
        firstReverseSpeed: 0,
        settledY: -1.2,
        midAirSpeed: 0,
        reversedFromLivePoseWithoutSnap: false,
        fullSceneRebuildsDelta: 2,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
      foregroundInspect: {
        targetHandle: "obj-hand-6",
        actorInstanceIdBefore: 21,
        actorInstanceIdDuring: 21,
        actorInstanceIdAfter: 21,
        materialInstanceIdBefore: 21,
        materialInstanceIdAfter: 21,
        midAirScale: 1.1,
        firstReverseScale: 1.0,
        firstReverseSpeed: 0,
        inspectReturningOnFirstReverse: false,
        settledScale: 1.0,
        midAirSpeed: 0,
        visibleThroughout: false,
        reversedFromLivePoseWithoutSnap: false,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
    },
    battlefieldHover: {
      targetHandle: "obj-s1-goblin-guide-0",
      actorInstanceIdBefore: 4,
      actorInstanceIdAfter: 4,
      actorVisibleDuringHover: true,
      actorRaisedDuringHover: true,
      htmlPreviewImgSpawned: true,
      htmlPreviewDelayMs: 284,
      fullSceneRebuildsDelta: 2,
    },
    cardInspection: {
      clickInspect: {
        targetHandle: "obj-hand-6",
        actorInstanceIdBefore: 21,
        actorMaterialIdBefore: 21,
        actorVisibleDuringInspect: false,
        actorInstanceIdAfterClose: 21,
        actorMaterialIdAfterClose: 21,
        overlayDialogMounted: true,
        zoomCardMounted: true,
        foilStageCreatedDelta: 1,
        foilStageActiveDuringInspect: 1,
        clickToInspectLatencyMs: 38.4,
        closeToRestoreLatencyMs: 265.1,
      },
      foilBattlefieldInspect: {
        targetHandle: "obj-s1-goblin-guide-0",
        actorInstanceIdBefore: 4,
        actorInstanceIdDuring: 4,
        actorInstanceIdAfterClose: 4,
        actorMaterialIdBefore: 4,
        actorMaterialIdDuring: 4,
        actorMaterialIdAfterClose: 4,
        faceSourceKeyBefore: "url:foil-guide",
        faceSourceKeyDuring: "url:foil-guide",
        hasFoilLeaseBefore: true,
        hasFoilLeaseDuring: false,
        hasFoilLeaseAfterClose: true,
        actorVisibleDuringInspect: false,
        enteredForegroundSpace: false,
        zoomCardMounted: true,
        foilStageCreatedDelta: 1,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
      tappedPermanentInspect: {
        targetHandle: "obj-s1-mogg-war-marshal-2",
        actorInstanceIdBefore: 6,
        actorInstanceIdDuring: 6,
        actorInstanceIdAfterClose: 6,
        actorMaterialIdBefore: 6,
        actorMaterialIdDuring: 6,
        actorMaterialIdAfterClose: 6,
        restingRotateDegBefore: 90,
        restingAbsRotationZBefore: 1.57,
        inspectAbsRotationZDuring: 1.57,
        restoredAbsRotationZAfterClose: 1.57,
        enteredForegroundSpace: false,
        returnedToWorldSpace: true,
        actorVisibleDuringInspect: false,
        zoomCardMounted: true,
        foilStageCreatedDelta: 1,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
      keyboardInspect: {
        targetHandle: "obj-hand-6",
        actorInstanceIdBefore: 21,
        actorVisibleDuringInspect: false,
        overlayDialogMounted: true,
        zoomCardMounted: true,
        foilStageCreatedDelta: 1,
        keyToInspectLatencyMs: 32.0,
      },
      soak50Cycles: {
        cyclesCompleted: 50,
        warmupCycle: 5,
        foilStageCreatedDelta: 50,
        foilStageDisposedDelta: 50,
        foilStageActiveAfter: 0,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
        activeActorDelta: 0,
        geometriesDelta: 0,
        materialsDelta: 0,
        texturesDelta: 0,
        geometriesAfterWarmupDelta: 0,
        materialsAfterWarmupDelta: 0,
        texturesAfterWarmupDelta: 0,
        cycleOpenLatencyMs: { samples: 50, medianMs: 30, p95Ms: 55, worstMs: 70 },
        cycleCloseLatencyMs: { samples: 50, medianMs: 20, p95Ms: 40, worstMs: 55 },
      },
    },
    graveyardBrowseInspect: {
      foldedStackDialogMounted: true,
      pileDialogClosedDuringInspect: true,
      pileDialogReopenedAfterInspect: true,
      inspectOverlayMounted: true,
      openToFanLatencyMs: 22.3,
      fanToInspectLatencyMs: 31.1,
      inspectDismissToFanLatencyMs: 251.4,
      graveyardActorCount: 0,
      inspectedActorPreserved: false,
    },
    libraryOpenScrub: {
      foldedStackDialogMounted: true,
      gpuReadbackCountDelta: 1,
      gpuReadbackTotalMsDelta: 48.2,
      dataUrlEncodeCountDelta: 1,
      dataUrlEncodeTotalMsDelta: 6.4,
      captureTotalMsDelta: 54.6,
      clickToOpenLatencyMs: 72.1,
      scrubCompleted: true,
      scrubSteps: 3,
      hiddenCardsConcealed: true,
      libraryCardCount: 40,
    },
    dragCastStackResolve: {
      sourceHandHandle: "obj-hand-6",
      stackSourceHandle: "obj-stack-piledriver-1",
      resolvedBattlefieldHandle: "obj-bf-piledriver-1",
      handActorInstanceId: 21,
      handActorMaterialId: 21,
      handActorSurvivedDuringCasting: false,
      handActorDisposedOnCasting: true,
      domCastSourceMounted: true,
      domCompactSpellStackMounted: true,
      handActorSurvivedOnStack: false,
      resolvedActorInstanceId: 49,
      resolvedActorMaterialId: 49,
      originatingActorSurvivedToDestination: false,
      actorsCreatedDelta: 1,
      actorsDisposedDelta: 1,
    },
    castWhileStackOccupied: {
      existingStackBeforeHandle: "stack-existing-1",
      existingStackAfterHandle: "stack-existing-2",
      newSpellHandHandle: "obj-hand-4",
      newSpellStackHandle: "stack-shock-1",
      existingActorInstanceIdBefore: 30,
      existingActorInstanceIdAfter: 31,
      existingMaterialIdBefore: 30,
      existingMaterialIdAfter: 31,
      newSpellActorInstanceIdBefore: 19,
      newSpellActorInstanceIdOnStack: 32,
      newSpellMaterialIdBefore: 19,
      newSpellMaterialIdOnStack: 32,
      physicalStackCountAfter: 0,
      domCompactSpellStackMounted: true,
      actorsDisposedDelta: 2,
    },
    immediateServerCast: {
      sourceHandHandle: "obj-hand-3",
      stackHandle: "stack-immediate-1",
      handActorInstanceId: 18,
      handActorMaterialId: 18,
      stackActorInstanceId: 33,
      stackActorMaterialId: 33,
      matchingActorCountOnStack: 0,
      domCastSourceMounted: true,
      domCompactSpellStackMounted: true,
      actorsDisposedDelta: 1,
    },
    cancelTargetedSpell: {
      sourceHandHandle: "obj-hand-0",
      handActorInstanceIdBefore: 15,
      handActorMaterialIdBefore: 15,
      castingActorInstanceId: null,
      castingActorMaterialId: null,
      castingEnteredForeground: false,
      domCastSourceMounted: true,
      restoredActorInstanceId: 34,
      restoredActorMaterialId: 34,
      restoredToHandZone: false,
      actorsDisposedDelta: 1,
    },
    resolveInstant: {
      sourceHandHandle: "obj-hand-4",
      stackHandle: "stack-shock-1",
      resolvedGraveyardHandle: "obj-gy-shock-1",
      originatingActorInstanceId: 19,
      originatingMaterialId: 19,
      travelEventRecorded: false,
      travelActorInstanceId: null,
      travelMaterialId: null,
      travelReason: null,
      activeTransientTravelAfterSettle: 0,
      graveyardContainsResolvedCard: false,
    },
    destroyIdenticalCreatures: {
      firstHandle: "obj-s1-goblin-guide-0",
      secondHandle: "obj-s1-goblin-guide-dup",
      secondRotatedHandle: "obj-s1-goblin-guide-surv",
      firstActorInstanceId: 4,
      secondActorInstanceId: 5,
      firstVisualId: "vc.1",
      secondVisualId: "vc.2",
      firstDestroyedTravelActorId: null,
      firstDestroyedTravelVisualId: null,
      survivorActorInstanceIdAfterFirst: 4,
      survivorVisualIdAfterFirst: "vc.1",
      secondDestroyedTravelActorId: null,
      secondDestroyedTravelVisualId: null,
      zeroIdentitySwaps: false,
    },
    boardWipe: {
      batchId: "batch-wipe-25",
      victimCount: 4,
      matchedTravelCount: 0,
      allVictimsSharedBatchId: false,
      allVictimActorIdsPreserved: false,
      allVictimsClearedFromBoard: false,
      activeTransientTravelAfterSettle: 1,
      leavingActorCountAfterSettle: 1,
      lifecycleEventsDelta: 0,
      actorsPooledAfter: 0,
      poolReusesAfter: 0,
      poolReusesDelta: 0,
    },
    replaySeekAndStep: {
      initialContinuityMode: null,
      forwardStepSentFromSequence: null,
      forwardStepContinuityMode: "replay-seek",
      forwardStepFramesDelta: 0,
      forwardStepTravelOrContinuityObserved: false,
      backwardSeekRequestFired: false,
      backwardSeekSentFromSequence: "2",
      backwardSeekContinuityMode: "forward",
      backwardSeekResetFramesDelta: 0,
      backwardSeekTransientTravelDelta: 1,
      activeTransientTravelAfterBackwardSeek: 1,
    },
    disconnectReconnect: {
      reconnectRequestObserved: false,
      reconnectContinuityMode: null,
      resetFramesDelta: 0,
      transientTravelDelta: 1,
      expectedActiveHandlesCount: 5,
      presentAuthoritativeHandlesCount: 3,
      orphanedPriorHandlesCount: 2,
      duplicateActorInstanceIdsCount: 1,
    },
  };
}

function strictPassingReport(): CardContinuityReport {
  return {
    viewport: { width: 800, height: 600 },
    renderer: "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device))",
    isSoftwareRenderer: true,
    webgl2ContextsDelta: 0,
    webgl2ContextLost: false,
    handHoverSweep: {
      cardsSwept: 7,
      fullSceneRebuildsDelta: 0,
      hoverFastPathUpdatesDelta: 8,
      actorsCreatedDelta: 0,
      actorsDisposedDelta: 0,
      frameTimesMs: { samples: 28, medianMs: 16.5, p95Ms: 24.0, worstMs: 30.1 },
      inputToRenderLatencyMs: { samples: 7, medianMs: 14.2, p95Ms: 19.0, worstMs: 22.0 },
      rapidSweepInputToRenderLatencyMs: { samples: 12, medianMs: 14.5, p95Ms: 20.0, worstMs: 24.0 },
    },
    midLiftInterruption: {
      handHover: {
        targetHandle: "obj-hand-2",
        actorInstanceIdBefore: 17,
        actorInstanceIdDuring: 17,
        actorInstanceIdAfter: 17,
        materialInstanceIdBefore: 17,
        materialInstanceIdAfter: 17,
        restingY: -1.2,
        midAirY: -1.04,
        firstReverseY: -1.08,
        firstReverseSpeed: 0.92,
        settledY: -1.2,
        midAirSpeed: 1.42,
        reversedFromLivePoseWithoutSnap: true,
        fullSceneRebuildsDelta: 0,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
      foregroundInspect: {
        targetHandle: "obj-hand-6",
        actorInstanceIdBefore: 21,
        actorInstanceIdDuring: 21,
        actorInstanceIdAfter: 21,
        materialInstanceIdBefore: 21,
        materialInstanceIdAfter: 21,
        midAirScale: 1.24,
        firstReverseScale: 1.18,
        firstReverseSpeed: 1.65,
        inspectReturningOnFirstReverse: true,
        settledScale: 1.0,
        midAirSpeed: 2.85,
        visibleThroughout: true,
        reversedFromLivePoseWithoutSnap: true,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
    },
    battlefieldHover: {
      targetHandle: "obj-s1-goblin-guide-0",
      actorInstanceIdBefore: 4,
      actorInstanceIdAfter: 4,
      actorVisibleDuringHover: true,
      actorRaisedDuringHover: true,
      htmlPreviewImgSpawned: false,
      htmlPreviewDelayMs: null,
      fullSceneRebuildsDelta: 0,
    },
    cardInspection: {
      clickInspect: {
        targetHandle: "obj-hand-6",
        actorInstanceIdBefore: 21,
        actorMaterialIdBefore: 21,
        actorVisibleDuringInspect: true,
        actorInstanceIdAfterClose: 21,
        actorMaterialIdAfterClose: 21,
        overlayDialogMounted: false,
        zoomCardMounted: false,
        foilStageCreatedDelta: 0,
        foilStageActiveDuringInspect: 0,
        clickToInspectLatencyMs: 15.0,
        closeToRestoreLatencyMs: 14.0,
      },
      foilBattlefieldInspect: {
        targetHandle: "obj-s1-goblin-guide-0",
        actorInstanceIdBefore: 4,
        actorInstanceIdDuring: 4,
        actorInstanceIdAfterClose: 4,
        actorMaterialIdBefore: 4,
        actorMaterialIdDuring: 4,
        actorMaterialIdAfterClose: 4,
        faceSourceKeyBefore: "url:https://cards.scryfall.io/foil-guide",
        faceSourceKeyDuring: "url:https://cards.scryfall.io/foil-guide",
        hasFoilLeaseBefore: true,
        hasFoilLeaseDuring: true,
        hasFoilLeaseAfterClose: true,
        actorVisibleDuringInspect: true,
        enteredForegroundSpace: true,
        zoomCardMounted: false,
        foilStageCreatedDelta: 0,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
      tappedPermanentInspect: {
        targetHandle: "obj-s1-mogg-war-marshal-2",
        actorInstanceIdBefore: 6,
        actorInstanceIdDuring: 6,
        actorInstanceIdAfterClose: 6,
        actorMaterialIdBefore: 6,
        actorMaterialIdDuring: 6,
        actorMaterialIdAfterClose: 6,
        restingRotateDegBefore: 90,
        restingAbsRotationZBefore: 1.57,
        inspectAbsRotationZDuring: 0.02,
        restoredAbsRotationZAfterClose: 1.57,
        enteredForegroundSpace: true,
        returnedToWorldSpace: true,
        actorVisibleDuringInspect: true,
        zoomCardMounted: false,
        foilStageCreatedDelta: 0,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
      },
      keyboardInspect: {
        targetHandle: "obj-hand-6",
        actorInstanceIdBefore: 21,
        actorVisibleDuringInspect: true,
        overlayDialogMounted: false,
        zoomCardMounted: false,
        foilStageCreatedDelta: 0,
        keyToInspectLatencyMs: 14.5,
      },
      soak50Cycles: {
        cyclesCompleted: 50,
        warmupCycle: 5,
        foilStageCreatedDelta: 0,
        foilStageDisposedDelta: 0,
        foilStageActiveAfter: 0,
        actorsCreatedDelta: 0,
        actorsDisposedDelta: 0,
        activeActorDelta: 0,
        geometriesDelta: 0,
        materialsDelta: 0,
        texturesDelta: 0,
        geometriesAfterWarmupDelta: 0,
        materialsAfterWarmupDelta: 0,
        texturesAfterWarmupDelta: 0,
        cycleOpenLatencyMs: { samples: 50, medianMs: 15, p95Ms: 22, worstMs: 28 },
        cycleCloseLatencyMs: { samples: 50, medianMs: 14, p95Ms: 21, worstMs: 25 },
      },
    },
    graveyardBrowseInspect: {
      foldedStackDialogMounted: false,
      pileDialogClosedDuringInspect: false,
      pileDialogReopenedAfterInspect: false,
      inspectOverlayMounted: false,
      openToFanLatencyMs: 18.0,
      fanToInspectLatencyMs: 15.0,
      inspectDismissToFanLatencyMs: 15.0,
      graveyardActorCount: 3,
      inspectedActorPreserved: true,
      emergedFromBoardPile: true,
    },
    libraryOpenScrub: {
      foldedStackDialogMounted: false,
      gpuReadbackCountDelta: 0,
      gpuReadbackTotalMsDelta: 0,
      dataUrlEncodeCountDelta: 0,
      dataUrlEncodeTotalMsDelta: 0,
      captureTotalMsDelta: 0,
      clickToOpenLatencyMs: 18.0,
      scrubCompleted: true,
      scrubSteps: 5,
      hiddenCardsConcealed: true,
      libraryCardCount: 40,
      scrubActorsMoved: true,
      scrubFrameTimesMs: { samples: 12, medianMs: 14, p95Ms: 22, worstMs: 32 },
    },
    dragCastStackResolve: {
      sourceHandHandle: "obj-hand-6",
      stackSourceHandle: "obj-stack-piledriver-1",
      resolvedBattlefieldHandle: "obj-bf-piledriver-1",
      handActorInstanceId: 21,
      handActorMaterialId: 21,
      handActorSurvivedDuringCasting: true,
      handActorDisposedOnCasting: false,
      domCastSourceMounted: false,
      domCompactSpellStackMounted: false,
      handActorSurvivedOnStack: true,
      resolvedActorInstanceId: 21,
      resolvedActorMaterialId: 21,
      originatingActorSurvivedToDestination: true,
      actorsCreatedDelta: 0,
      actorsDisposedDelta: 0,
      inputResponsiveWhileHeld: true,
    },
    castWhileStackOccupied: {
      existingStackBeforeHandle: "stack-existing-1",
      existingStackAfterHandle: "stack-existing-2",
      newSpellHandHandle: "obj-hand-4",
      newSpellStackHandle: "stack-shock-1",
      existingActorInstanceIdBefore: 21,
      existingActorInstanceIdAfter: 21,
      existingMaterialIdBefore: 21,
      existingMaterialIdAfter: 21,
      newSpellActorInstanceIdBefore: 19,
      newSpellActorInstanceIdOnStack: 19,
      newSpellMaterialIdBefore: 19,
      newSpellMaterialIdOnStack: 19,
      physicalStackCountAfter: 2,
      domCompactSpellStackMounted: false,
      actorsDisposedDelta: 0,
    },
    immediateServerCast: {
      sourceHandHandle: "obj-hand-3",
      stackHandle: "stack-immediate-1",
      handActorInstanceId: 18,
      handActorMaterialId: 18,
      stackActorInstanceId: 18,
      stackActorMaterialId: 18,
      matchingActorCountOnStack: 1,
      domCastSourceMounted: false,
      domCompactSpellStackMounted: false,
      actorsDisposedDelta: 0,
    },
    cancelTargetedSpell: {
      sourceHandHandle: "obj-hand-0",
      handActorInstanceIdBefore: 15,
      handActorMaterialIdBefore: 15,
      castingActorInstanceId: 15,
      castingActorMaterialId: 15,
      castingEnteredForeground: true,
      domCastSourceMounted: false,
      restoredActorInstanceId: 15,
      restoredActorMaterialId: 15,
      restoredToHandZone: true,
      actorsDisposedDelta: 0,
    },
    resolveInstant: {
      sourceHandHandle: "obj-hand-4",
      stackHandle: "stack-shock-1",
      resolvedGraveyardHandle: "obj-gy-shock-1",
      originatingActorInstanceId: 19,
      originatingMaterialId: 19,
      travelEventRecorded: true,
      travelActorInstanceId: 19,
      travelMaterialId: 19,
      travelReason: "resolve-spell",
      activeTransientTravelAfterSettle: 0,
      graveyardContainsResolvedCard: true,
    },
    destroyIdenticalCreatures: {
      firstHandle: "obj-s1-goblin-guide-0",
      secondHandle: "obj-s1-goblin-guide-dup",
      secondRotatedHandle: "obj-s1-goblin-guide-surv",
      firstActorInstanceId: 4,
      secondActorInstanceId: 5,
      firstVisualId: "vc.1",
      secondVisualId: "vc.2",
      firstDestroyedTravelActorId: 4,
      firstDestroyedTravelVisualId: "vc.1",
      survivorActorInstanceIdAfterFirst: 5,
      survivorVisualIdAfterFirst: "vc.2",
      secondDestroyedTravelActorId: 5,
      secondDestroyedTravelVisualId: "vc.2",
      zeroIdentitySwaps: true,
    },
    boardWipe: {
      batchId: "batch-wipe-25",
      victimCount: 4,
      matchedTravelCount: 4,
      allVictimsSharedBatchId: true,
      allVictimActorIdsPreserved: true,
      allVictimsClearedFromBoard: true,
      activeTransientTravelAfterSettle: 0,
      leavingActorCountAfterSettle: 0,
      lifecycleEventsDelta: 8,
      actorsPooledAfter: 4,
      poolReusesAfter: 3,
      poolReusesDelta: 2,
    },
    replaySeekAndStep: {
      initialContinuityMode: "replay-seek",
      forwardStepSentFromSequence: "1",
      forwardStepContinuityMode: "forward",
      forwardStepFramesDelta: 1,
      forwardStepTravelOrContinuityObserved: true,
      backwardSeekRequestFired: true,
      backwardSeekSentFromSequence: null,
      backwardSeekContinuityMode: "replay-seek",
      backwardSeekResetFramesDelta: 1,
      backwardSeekTransientTravelDelta: 0,
      activeTransientTravelAfterBackwardSeek: 0,
    },
    disconnectReconnect: {
      reconnectRequestObserved: true,
      reconnectContinuityMode: "snapshot-reset",
      resetFramesDelta: 1,
      transientTravelDelta: 0,
      expectedActiveHandlesCount: 5,
      presentAuthoritativeHandlesCount: 5,
      orphanedPriorHandlesCount: 0,
      duplicateActorInstanceIdsCount: 0,
    },
  };
}

describe("card-continuity-gates", () => {
  it("parses CLI flags for baseline, strict, and phase filters", () => {
    expect(parseContinuityCliArgs([])).toEqual({
      mode: "baseline",
      phases: [],
      soakCycles: 50,
    });
    expect(parseContinuityCliArgs(["--strict"])).toEqual({
      mode: "strict",
      phases: ["3", "4", "5", "6"],
      soakCycles: 50,
    });
    expect(parseContinuityCliArgs(["--strict", "--phase=3,5", "--soak-cycles=10"])).toEqual({
      mode: "strict",
      phases: ["3", "5"],
      soakCycles: 10,
    });
    expect(() => parseContinuityCliArgs(["--phase=9"])).toThrow();
    expect(parseContinuityCliArgs(["--strict", "--swiftshader"]).swiftShader).toBe(true);
  });

  it("recognizes CPU renderers without classifying ANGLE itself as software", () => {
    expect(isSoftwareRenderer("ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero)))")).toBe(true);
    expect(isSoftwareRenderer("llvmpipe (LLVM 18.1.8, 256 bits)")).toBe(true);
    expect(isSoftwareRenderer("ANGLE (NVIDIA, NVIDIA GeForce RTX 4070 Ti, D3D11)")).toBe(false);
    expect(isSoftwareRenderer(null)).toBe(false);
  });

  it("accepts measured SwiftShader timings only on software and still rejects stalled draws", () => {
    const report = strictPassingReport();
    const hover = report.handHoverSweep;
    hover.frameTimesMs = { samples: 87, medianMs: 640.2, p95Ms: 1249.9, worstMs: 2002.6 };
    hover.inputToRenderLatencyMs = { samples: 7, medianMs: 646.9, p95Ms: 660.6, worstMs: 663.6 };
    hover.rapidSweepInputToRenderLatencyMs = { samples: 12, medianMs: 647.3, p95Ms: 689.3, worstMs: 728.2 };
    report.libraryOpenScrub.scrubFrameTimesMs = {
      samples: 7, medianMs: 1807.8, p95Ms: 1837.2, worstMs: 1854.1,
    };
    const failures = () => evaluateContinuityReport(report, {
      mode: "strict", phases: ["3", "4"], soakCycles: 50,
    }).filter((gate) => !gate.pass).map((gate) => gate.id);
    const hoverGate = "strict.phase3.hand-hover-zero-rebuilds";
    const scrubGate = "strict.phase4.library-zero-gpu-readback";
    expect(failures()).toEqual([]);
    report.isSoftwareRenderer = false;
    expect(failures()).toEqual([hoverGate, scrubGate]);

    report.isSoftwareRenderer = true;
    hover.fullSceneRebuildsDelta = 1;
    report.libraryOpenScrub.gpuReadbackCountDelta = 1;
    expect(failures()).toEqual([hoverGate, scrubGate]);
    hover.fullSceneRebuildsDelta = 0;
    report.libraryOpenScrub.gpuReadbackCountDelta = 0;
    hover.inputToRenderLatencyMs.worstMs = 3_001;
    expect(failures()).toEqual([hoverGate]);
    hover.inputToRenderLatencyMs.worstMs = 663.6;
    hover.frameTimesMs = { samples: 87, medianMs: 1_501, p95Ms: 1_800, worstMs: 2_003 };
    const scrub = report.libraryOpenScrub.scrubFrameTimesMs;
    scrub.medianMs = 2_500;
    scrub.p95Ms = 3_000;
    scrub.worstMs = 3_500;
    expect(failures()).toEqual([hoverGate]);
    scrub.worstMs = 3_501;
    expect(failures()).toEqual([hoverGate, scrubGate]);
  });

  it("allows a two-frame SwiftShader rapid sweep tail without accepting sustained stalls", () => {
    const report = strictPassingReport();
    const hover = report.handHoverSweep;
    const rapid = { samples: 12, medianMs: 1286.5, p95Ms: 2493.6, worstMs: 2556.9 };
    hover.rapidSweepInputToRenderLatencyMs = rapid;
    const passes = () => evaluateContinuityReport(report, {
      mode: "strict", phases: ["3"], soakCycles: 10,
    }).find((gate) => gate.id === "strict.phase3.hand-hover-zero-rebuilds")?.pass;

    report.isSoftwareRenderer = false;
    expect(passes()).toBe(false);
    report.isSoftwareRenderer = true;
    hover.frameTimesMs = { samples: 87, medianMs: 1284.4, p95Ms: 1344.8, worstMs: 2556.4 };
    hover.inputToRenderLatencyMs = { samples: 7, medianMs: 1317.6, p95Ms: 1398, worstMs: 1459.1 };
    expect(passes()).toBe(true);
    rapid.p95Ms = rapid.worstMs = 3_000;
    expect(passes()).toBe(true);
    rapid.worstMs = 3_001;
    expect(passes()).toBe(false);
    rapid.worstMs = 3_000;
    rapid.medianMs = 2_001;
    expect(passes()).toBe(false);
    rapid.medianMs = 1286.5;
    hover.frameTimesMs.p95Ms = 2_001;
    expect(passes()).toBe(false);
    hover.frameTimesMs.p95Ms = 1344.8;
    hover.inputToRenderLatencyMs.p95Ms = hover.inputToRenderLatencyMs.worstMs = 2_001;
    expect(passes()).toBe(false);
  });

  it("keeps the first inspection return even if the driver reads it several frames later", () => {
    const frames: (() => void)[] = [];
    const mid = {
      actorInstanceId: 32, materialInstanceId: 32, visible: true, raised: false,
      position: { x: 0, y: 0, z: 0 }, velocity: { x: 0, y: 1, z: 0 },
      inspected: true, currentSpace: "foreground" as const, scale: 0.1342,
    };
    const returning = {
      ...mid, inspected: false, inspectReturning: true, currentSpace: "camera" as const,
      scale: 0.0953,
    };
    let actor: typeof mid | typeof returning = mid;
    const sample = sampleMidLift(
      { kind: "inspect", handle: "obj-hand-6" },
      () => actor,
      (watch) => frames.push(watch),
    );
    frames.shift()!(); // Still lifting while Escape is in flight.
    expect(sample?.firstReverse).toBeUndefined();
    actor = returning;
    frames.shift()!();
    actor = { ...returning, scale: 0.0839 };
    expect(frames).toHaveLength(0);
    expect(sample?.firstReverse).toEqual(returning);

    const report = strictPassingReport();
    const inspect = report.midLiftInterruption.foregroundInspect;
    inspect.midAirScale = mid.scale;
    inspect.settledScale = 0.0791;
    const passes = (scale: number) => {
      inspect.firstReverseScale = scale;
      return evaluateContinuityReport(report, {
        mode: "strict", phases: ["3"], soakCycles: 10,
      }).find((gate) => gate.id === "strict.phase3.mid-lift-interruption")?.pass;
    };
    expect(passes(returning.scale)).toBe(true);
    expect(passes(actor.scale)).toBe(false);
    expect(passes(inspect.settledScale)).toBe(false);
  });

  it("records a hand snap on release instead of looking for a later passing frame", () => {
    const target = { kind: "hand" as const, handle: "obj-hand-2", restY: -0.7009 };
    const rest = {
      actorInstanceId: 28, materialInstanceId: 28, visible: true, raised: false,
      position: { x: 0, y: target.restY, z: 0 }, velocity: { x: 0, y: 0, z: 0 }, scale: 0.0791,
    };
    const lifted = {
      ...rest, raised: true, position: { ...rest.position, y: -0.5079 },
      velocity: { ...rest.velocity, y: 1 },
    };
    let actor = lifted;
    const frames: (() => void)[] = [];
    const sample = sampleMidLift(target, () => actor, (watch) => frames.push(watch));
    actor = rest;
    frames.shift()!();
    expect(sample?.firstReverse).toEqual(rest);
    expect(frames).toHaveLength(0);
  });

  it("summarizes timing distributions accurately", () => {
    expect(summarizeDistributionMs([])).toEqual({
      samples: 0,
      medianMs: 0,
      p95Ms: 0,
      worstMs: 0,
    });
    expect(summarizeDistributionMs([40, 10, 20, 30, 50])).toEqual({
      samples: 5,
      medianMs: 30,
      p95Ms: 40,
      worstMs: 50,
    });
  });

  it("passes baseline mode and fails strict mode on Phase 0 defect signatures", () => {
    const report = phase0BaselineReport();
    const baseline = evaluateContinuityReport(report, {
      mode: "baseline",
      phases: [],
      soakCycles: 50,
    });
    expect(baseline.length).toBeGreaterThanOrEqual(8);
    expect(baseline.every((o) => o.pass)).toBe(true);

    const strictAll = evaluateContinuityReport(report, {
      mode: "strict",
      phases: ["3", "4", "5", "6"],
      soakCycles: 50,
    });
    expect(strictAll.length).toBe(21);
    expect(strictAll.every((o) => !o.pass)).toBe(true);
  });

  it("passes strict mode across all phases once continuity invariants hold", () => {
    const report = strictPassingReport();
    const strictAll = evaluateContinuityReport(report, {
      mode: "strict",
      phases: ["3", "4", "5", "6"],
      soakCycles: 50,
    });
    expect(strictAll.length).toBe(21);
    expect(strictAll.every((o) => o.pass)).toBe(true);

    const phase4Only = evaluateContinuityReport(report, {
      mode: "strict",
      phases: ["4"],
      soakCycles: 50,
    });
    expect(phase4Only.map((o) => o.phase)).toEqual(["4", "4"]);
  });

  it("fails strict Phase 3 gate when frame-time samples are missing or exceed budget", () => {
    const missingSamples = strictPassingReport();
    missingSamples.handHoverSweep.frameTimesMs = {
      samples: 0,
      medianMs: 0,
      p95Ms: 0,
      worstMs: 0,
    };
    const missingOutcome = evaluateContinuityReport(missingSamples, {
      mode: "strict",
      phases: ["3"],
      soakCycles: 50,
    }).find((o) => o.id === "strict.phase3.hand-hover-zero-rebuilds");
    expect(missingOutcome?.pass).toBe(false);

    const hwStall = strictPassingReport();
    hwStall.isSoftwareRenderer = false;
    hwStall.handHoverSweep.frameTimesMs = {
      samples: 24,
      medianMs: 42.0,
      p95Ms: 85.0,
      worstMs: 160.0,
    };
    const hwStallOutcome = evaluateContinuityReport(hwStall, {
      mode: "strict",
      phases: ["3"],
      soakCycles: 50,
    }).find((o) => o.id === "strict.phase3.hand-hover-zero-rebuilds");
    expect(hwStallOutcome?.pass).toBe(false);
  });

  it("enforces single WebGL2 context, input-to-render latency, graveyard emergence, library scrub frames, and non-blocking cast input", () => {
    const extraCtx = strictPassingReport();
    extraCtx.webgl2ContextsDelta = 1;
    expect(
      evaluateContinuityReport(extraCtx, { mode: "strict", phases: ["3"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase3.single-webgl2-context",
      )?.pass,
    ).toBe(false);

    const slowInput = strictPassingReport();
    slowInput.isSoftwareRenderer = false;
    slowInput.handHoverSweep.inputToRenderLatencyMs = {
      samples: 7,
      medianMs: 45,
      p95Ms: 85,
      worstMs: 140,
    };
    expect(
      evaluateContinuityReport(slowInput, { mode: "strict", phases: ["3"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase3.hand-hover-zero-rebuilds",
      )?.pass,
    ).toBe(false);

    // Missing or insufficient rapid-sweep coverage must fail even if initial pass succeeded.
    const missingRapid = strictPassingReport();
    missingRapid.handHoverSweep.rapidSweepInputToRenderLatencyMs = undefined;
    expect(
      evaluateContinuityReport(missingRapid, { mode: "strict", phases: ["3"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase3.hand-hover-zero-rebuilds",
      )?.pass,
    ).toBe(false);

    const shortRapid = strictPassingReport();
    shortRapid.handHoverSweep.rapidSweepInputToRenderLatencyMs = {
      samples: 3,
      medianMs: 12,
      p95Ms: 15,
      worstMs: 18,
    };
    expect(
      evaluateContinuityReport(shortRapid, { mode: "strict", phases: ["3"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase3.hand-hover-zero-rebuilds",
      )?.pass,
    ).toBe(false);

    const noEmerge = strictPassingReport();
    noEmerge.graveyardBrowseInspect.emergedFromBoardPile = false;
    expect(
      evaluateContinuityReport(noEmerge, { mode: "strict", phases: ["4"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase4.graveyard-physical-fan",
      )?.pass,
    ).toBe(false);

    const frozenCast = strictPassingReport();
    frozenCast.dragCastStackResolve.inputResponsiveWhileHeld = false;
    expect(
      evaluateContinuityReport(frozenCast, { mode: "strict", phases: ["5"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase5.casting-and-stack-continuity",
      )?.pass,
    ).toBe(false);

    // Context loss must fail strict WebGL2 gate.
    const ctxLost = strictPassingReport();
    ctxLost.webgl2ContextLost = true;
    expect(
      evaluateContinuityReport(ctxLost, { mode: "strict", phases: ["3"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase3.single-webgl2-context",
      )?.pass,
    ).toBe(false);

    // Omitted optional measurements must fail strict gates (never default to pass).
    const missingMetrics = strictPassingReport();
    missingMetrics.webgl2ContextsDelta = undefined;
    missingMetrics.webgl2ContextLost = undefined;
    missingMetrics.graveyardBrowseInspect.emergedFromBoardPile = undefined;
    missingMetrics.libraryOpenScrub.scrubFrameTimesMs = undefined;
    missingMetrics.libraryOpenScrub.scrubActorsMoved = undefined;
    missingMetrics.dragCastStackResolve.inputResponsiveWhileHeld = undefined;
    const missingOutcomes = evaluateContinuityReport(missingMetrics, {
      mode: "strict",
      phases: ["3", "4", "5"],
      soakCycles: 50,
    });
    expect(
      missingOutcomes.find((o) => o.id === "strict.phase3.single-webgl2-context")?.pass,
    ).toBe(false);
    expect(
      missingOutcomes.find((o) => o.id === "strict.phase4.graveyard-physical-fan")?.pass,
    ).toBe(false);
    expect(
      missingOutcomes.find((o) => o.id === "strict.phase4.library-zero-gpu-readback")?.pass,
    ).toBe(false);
    expect(
      missingOutcomes.find((o) => o.id === "strict.phase5.casting-and-stack-continuity")?.pass,
    ).toBe(false);

    // Insufficient scrub steps, frozen scrub actors, and excessive scrub frame times must fail.
    const zeroScrubSteps = strictPassingReport();
    zeroScrubSteps.libraryOpenScrub.scrubSteps = 0;
    expect(
      evaluateContinuityReport(zeroScrubSteps, { mode: "strict", phases: ["4"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase4.library-zero-gpu-readback",
      )?.pass,
    ).toBe(false);

    const frozenScrub = strictPassingReport();
    frozenScrub.libraryOpenScrub.scrubActorsMoved = false;
    expect(
      evaluateContinuityReport(frozenScrub, { mode: "strict", phases: ["4"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase4.library-zero-gpu-readback",
      )?.pass,
    ).toBe(false);

    const slowScrub = strictPassingReport();
    slowScrub.isSoftwareRenderer = false;
    slowScrub.libraryOpenScrub.scrubFrameTimesMs = {
      samples: 10,
      medianMs: 40,
      p95Ms: 70,
      worstMs: 120,
    };
    expect(
      evaluateContinuityReport(slowScrub, { mode: "strict", phases: ["4"], soakCycles: 50 }).find(
        (o) => o.id === "strict.phase4.library-zero-gpu-readback",
      )?.pass,
    ).toBe(false);

    // Verify --report-out CLI flag parsing.
    expect(
      parseContinuityCliArgs([
        "--strict",
        "--soak-cycles=10",
        "--report-out=target/card-continuity-report.json",
      ]),
    ).toEqual({
      mode: "strict",
      phases: ["3", "4", "5", "6"],
      soakCycles: 10,
      reportOut: "target/card-continuity-report.json",
    });
  });
});
