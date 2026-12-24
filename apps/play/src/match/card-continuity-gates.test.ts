import { describe, expect, it } from "bun:test";
import {
  evaluateContinuityReport,
  parseContinuityCliArgs,
  summarizeDistributionMs,
  type CardContinuityReport,
} from "./card-continuity-gates";

function phase0BaselineReport(): CardContinuityReport {
  return {
    viewport: { width: 800, height: 600 },
    renderer: "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device))",
    isSoftwareRenderer: true,
    handHoverSweep: {
      cardsSwept: 7,
      fullSceneRebuildsDelta: 14,
      hoverFastPathUpdatesDelta: 0,
      actorsCreatedDelta: 0,
      actorsDisposedDelta: 0,
      frameTimesMs: { samples: 28, medianMs: 16.7, p95Ms: 42.1, worstMs: 65.4 },
      inputToRenderLatencyMs: { samples: 7, medianMs: 19.2, p95Ms: 38.4, worstMs: 41.0 },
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
  };
}

function strictPassingReport(): CardContinuityReport {
  return {
    viewport: { width: 800, height: 600 },
    renderer: "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device))",
    isSoftwareRenderer: true,
    handHoverSweep: {
      cardsSwept: 7,
      fullSceneRebuildsDelta: 0,
      hoverFastPathUpdatesDelta: 8,
      actorsCreatedDelta: 0,
      actorsDisposedDelta: 0,
      frameTimesMs: { samples: 28, medianMs: 16.5, p95Ms: 24.0, worstMs: 30.1 },
      inputToRenderLatencyMs: { samples: 7, medianMs: 14.2, p95Ms: 19.0, worstMs: 22.0 },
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
      scrubSteps: 3,
      hiddenCardsConcealed: true,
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
    expect(strictAll.length).toBe(9);
    expect(strictAll.every((o) => !o.pass)).toBe(true);
  });

  it("passes strict mode across all phases once continuity invariants hold", () => {
    const report = strictPassingReport();
    const strictAll = evaluateContinuityReport(report, {
      mode: "strict",
      phases: ["3", "4", "5", "6"],
      soakCycles: 50,
    });
    expect(strictAll.length).toBe(9);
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
});
