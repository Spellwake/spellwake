export type ContinuityMode = "baseline" | "strict";
export type ContinuityStrictPhase = "3" | "4" | "5" | "6" | "all";

export type TimingDistributionMs = {
  samples: number;
  medianMs: number;
  p95Ms: number;
  worstMs: number;
};

export type HandHoverSweepMetrics = {
  cardsSwept: number;
  fullSceneRebuildsDelta: number;
  hoverFastPathUpdatesDelta: number;
  actorsCreatedDelta: number;
  actorsDisposedDelta: number;
  frameTimesMs: TimingDistributionMs;
  inputToRenderLatencyMs: TimingDistributionMs;
  rapidSweepInputToRenderLatencyMs?: TimingDistributionMs | undefined;
};

export type BattlefieldHoverMetrics = {
  targetHandle: string;
  actorInstanceIdBefore: number | null;
  actorInstanceIdAfter: number | null;
  actorVisibleDuringHover: boolean;
  actorRaisedDuringHover: boolean;
  htmlPreviewImgSpawned: boolean;
  htmlPreviewDelayMs: number | null;
  fullSceneRebuildsDelta: number;
};

export type ClickInspectMetrics = {
  targetHandle: string;
  actorInstanceIdBefore: number | null;
  actorMaterialIdBefore: number | null;
  actorVisibleDuringInspect: boolean;
  actorInstanceIdAfterClose: number | null;
  actorMaterialIdAfterClose: number | null;
  overlayDialogMounted: boolean;
  zoomCardMounted: boolean;
  foilStageCreatedDelta: number;
  foilStageActiveDuringInspect: number;
  clickToInspectLatencyMs: number;
  closeToRestoreLatencyMs: number;
};

export type KeyboardInspectMetrics = {
  targetHandle: string;
  actorInstanceIdBefore: number | null;
  actorVisibleDuringInspect: boolean;
  overlayDialogMounted: boolean;
  zoomCardMounted: boolean;
  foilStageCreatedDelta: number;
  keyToInspectLatencyMs: number;
};

export type InspectionSoakMetrics = {
  cyclesCompleted: number;
  warmupCycle: number;
  foilStageCreatedDelta: number;
  foilStageDisposedDelta: number;
  foilStageActiveAfter: number;
  actorsCreatedDelta: number;
  actorsDisposedDelta: number;
  activeActorDelta: number;
  geometriesDelta: number;
  materialsDelta: number;
  texturesDelta: number;
  geometriesAfterWarmupDelta: number;
  materialsAfterWarmupDelta: number;
  texturesAfterWarmupDelta: number;
  cycleOpenLatencyMs: TimingDistributionMs;
  cycleCloseLatencyMs: TimingDistributionMs;
};

export type GraveyardBrowseInspectMetrics = {
  foldedStackDialogMounted: boolean;
  pileDialogClosedDuringInspect: boolean;
  pileDialogReopenedAfterInspect: boolean;
  inspectOverlayMounted: boolean;
  openToFanLatencyMs: number;
  fanToInspectLatencyMs: number;
  inspectDismissToFanLatencyMs: number;
  emergedFromBoardPile?: boolean | undefined;
};

export type LibraryOpenScrubMetrics = {
  foldedStackDialogMounted: boolean;
  gpuReadbackCountDelta: number;
  gpuReadbackTotalMsDelta: number;
  dataUrlEncodeCountDelta: number;
  dataUrlEncodeTotalMsDelta: number;
  captureTotalMsDelta: number;
  clickToOpenLatencyMs: number;
  scrubCompleted: boolean;
  scrubSteps: number;
  hiddenCardsConcealed: boolean;
  scrubFrameTimesMs?: TimingDistributionMs | undefined;
  scrubActorsMoved?: boolean | undefined;
};

export type DragCastStackResolveMetrics = {
  sourceHandHandle: string;
  stackSourceHandle: string;
  resolvedBattlefieldHandle: string;
  handActorInstanceId: number | null;
  handActorMaterialId: number | null;
  handActorSurvivedDuringCasting: boolean;
  handActorDisposedOnCasting: boolean;
  domCastSourceMounted: boolean;
  domCompactSpellStackMounted: boolean;
  handActorSurvivedOnStack: boolean;
  resolvedActorInstanceId: number | null;
  resolvedActorMaterialId: number | null;
  originatingActorSurvivedToDestination: boolean;
  inputResponsiveWhileHeld?: boolean | undefined;
  actorsCreatedDelta: number;
  actorsDisposedDelta: number;
};

export type MidLiftInterruptionMetrics = {
  handHover: {
    targetHandle: string;
    actorInstanceIdBefore: number | null;
    actorInstanceIdDuring: number | null;
    actorInstanceIdAfter: number | null;
    materialInstanceIdBefore: number | null;
    materialInstanceIdAfter: number | null;
    restingY: number;
    midAirY: number;
    firstReverseY: number;
    firstReverseSpeed: number;
    settledY: number;
    midAirSpeed: number;
    reversedFromLivePoseWithoutSnap: boolean;
    fullSceneRebuildsDelta: number;
    actorsCreatedDelta: number;
    actorsDisposedDelta: number;
  };
  foregroundInspect: {
    targetHandle: string;
    actorInstanceIdBefore: number | null;
    actorInstanceIdDuring: number | null;
    actorInstanceIdAfter: number | null;
    materialInstanceIdBefore: number | null;
    materialInstanceIdAfter: number | null;
    midAirScale: number;
    firstReverseScale: number;
    firstReverseSpeed: number;
    inspectReturningOnFirstReverse: boolean;
    settledScale: number;
    midAirSpeed: number;
    visibleThroughout: boolean;
    reversedFromLivePoseWithoutSnap: boolean;
    actorsCreatedDelta: number;
    actorsDisposedDelta: number;
  };
};

export type FoilBattlefieldInspectMetrics = {
  targetHandle: string;
  actorInstanceIdBefore: number | null;
  actorInstanceIdDuring: number | null;
  actorInstanceIdAfterClose: number | null;
  actorMaterialIdBefore: number | null;
  actorMaterialIdDuring: number | null;
  actorMaterialIdAfterClose: number | null;
  faceSourceKeyBefore: string;
  faceSourceKeyDuring: string;
  hasFoilLeaseBefore: boolean;
  hasFoilLeaseDuring: boolean;
  hasFoilLeaseAfterClose: boolean;
  actorVisibleDuringInspect: boolean;
  enteredForegroundSpace: boolean;
  zoomCardMounted: boolean;
  foilStageCreatedDelta: number;
  actorsCreatedDelta: number;
  actorsDisposedDelta: number;
};

export type TappedPermanentInspectMetrics = {
  targetHandle: string;
  actorInstanceIdBefore: number | null;
  actorInstanceIdDuring: number | null;
  actorInstanceIdAfterClose: number | null;
  actorMaterialIdBefore: number | null;
  actorMaterialIdDuring: number | null;
  actorMaterialIdAfterClose: number | null;
  restingRotateDegBefore: number | null;
  restingAbsRotationZBefore: number;
  inspectAbsRotationZDuring: number;
  restoredAbsRotationZAfterClose: number;
  enteredForegroundSpace: boolean;
  returnedToWorldSpace: boolean;
  actorVisibleDuringInspect: boolean;
  zoomCardMounted: boolean;
  foilStageCreatedDelta: number;
  actorsCreatedDelta: number;
  actorsDisposedDelta: number;
};

export type CastWhileStackOccupiedMetrics = {
  existingStackBeforeHandle: string;
  existingStackAfterHandle: string;
  newSpellHandHandle: string;
  newSpellStackHandle: string;
  existingActorInstanceIdBefore: number | null;
  existingActorInstanceIdAfter: number | null;
  existingMaterialIdBefore: number | null;
  existingMaterialIdAfter: number | null;
  newSpellActorInstanceIdBefore: number | null;
  newSpellActorInstanceIdOnStack: number | null;
  newSpellMaterialIdBefore: number | null;
  newSpellMaterialIdOnStack: number | null;
  physicalStackCountAfter: number;
  domCompactSpellStackMounted: boolean;
  actorsDisposedDelta: number;
};

export type ImmediateServerCastMetrics = {
  sourceHandHandle: string;
  stackHandle: string;
  handActorInstanceId: number | null;
  handActorMaterialId: number | null;
  stackActorInstanceId: number | null;
  stackActorMaterialId: number | null;
  matchingActorCountOnStack: number;
  domCastSourceMounted: boolean;
  domCompactSpellStackMounted: boolean;
  actorsDisposedDelta: number;
};

export type CancelTargetedSpellMetrics = {
  sourceHandHandle: string;
  handActorInstanceIdBefore: number | null;
  handActorMaterialIdBefore: number | null;
  castingActorInstanceId: number | null;
  castingActorMaterialId: number | null;
  castingEnteredForeground: boolean;
  domCastSourceMounted: boolean;
  restoredActorInstanceId: number | null;
  restoredActorMaterialId: number | null;
  restoredToHandZone: boolean;
  actorsDisposedDelta: number;
};

export type ResolveInstantMetrics = {
  sourceHandHandle: string;
  stackHandle: string;
  resolvedGraveyardHandle: string;
  originatingActorInstanceId: number | null;
  originatingMaterialId: number | null;
  travelEventRecorded: boolean;
  travelActorInstanceId: number | null;
  travelMaterialId: number | null;
  travelReason: string | null;
  activeTransientTravelAfterSettle: number;
  graveyardContainsResolvedCard: boolean;
};

export type DestroyIdenticalCreaturesMetrics = {
  firstHandle: string;
  secondHandle: string;
  secondRotatedHandle: string;
  firstActorInstanceId: number | null;
  secondActorInstanceId: number | null;
  firstVisualId: string | null;
  secondVisualId: string | null;
  firstDestroyedTravelActorId: number | null;
  firstDestroyedTravelVisualId: string | null;
  survivorActorInstanceIdAfterFirst: number | null;
  survivorVisualIdAfterFirst: string | null;
  secondDestroyedTravelActorId: number | null;
  secondDestroyedTravelVisualId: string | null;
  zeroIdentitySwaps: boolean;
};

export type BoardWipeMetrics = {
  batchId: string;
  victimCount: number;
  matchedTravelCount: number;
  allVictimsSharedBatchId: boolean;
  allVictimActorIdsPreserved: boolean;
  allVictimsClearedFromBoard: boolean;
  activeTransientTravelAfterSettle: number;
  leavingActorCountAfterSettle: number;
  lifecycleEventsDelta: number;
  actorsPooledAfter: number;
  poolReusesAfter: number;
  poolReusesDelta: number;
};

export type ReplaySeekAndStepMetrics = {
  initialContinuityMode: string | null;
  forwardStepSentFromSequence: string | null;
  forwardStepContinuityMode: string | null;
  forwardStepFramesDelta: number;
  forwardStepTravelOrContinuityObserved: boolean;
  backwardSeekRequestFired: boolean;
  backwardSeekSentFromSequence: string | null;
  backwardSeekContinuityMode: string | null;
  backwardSeekResetFramesDelta: number;
  backwardSeekTransientTravelDelta: number;
  activeTransientTravelAfterBackwardSeek: number;
};

export type DisconnectReconnectMetrics = {
  reconnectRequestObserved: boolean;
  reconnectContinuityMode: string | null;
  resetFramesDelta: number;
  transientTravelDelta: number;
  expectedActiveHandlesCount: number;
  presentAuthoritativeHandlesCount: number;
  orphanedPriorHandlesCount: number;
  duplicateActorInstanceIdsCount: number;
};

export type CardContinuityReport = {
  viewport: { width: number; height: number };
  renderer: string | null;
  isSoftwareRenderer: boolean;
  webgl2ContextsDelta?: number | undefined;
  webgl2ContextLost?: boolean | undefined;
  handHoverSweep: HandHoverSweepMetrics;
  midLiftInterruption: MidLiftInterruptionMetrics;
  battlefieldHover: BattlefieldHoverMetrics;
  cardInspection: {
    clickInspect: ClickInspectMetrics;
    foilBattlefieldInspect: FoilBattlefieldInspectMetrics;
    tappedPermanentInspect: TappedPermanentInspectMetrics;
    keyboardInspect: KeyboardInspectMetrics;
    soak50Cycles: InspectionSoakMetrics;
  };
  graveyardBrowseInspect: GraveyardBrowseInspectMetrics & {
    graveyardActorCount: number;
    inspectedActorPreserved: boolean;
  };
  libraryOpenScrub: LibraryOpenScrubMetrics & {
    libraryCardCount: number;
  };
  dragCastStackResolve: DragCastStackResolveMetrics;
  castWhileStackOccupied: CastWhileStackOccupiedMetrics;
  immediateServerCast: ImmediateServerCastMetrics;
  cancelTargetedSpell: CancelTargetedSpellMetrics;
  resolveInstant: ResolveInstantMetrics;
  destroyIdenticalCreatures: DestroyIdenticalCreaturesMetrics;
  boardWipe: BoardWipeMetrics;
  replaySeekAndStep: ReplaySeekAndStepMetrics;
  disconnectReconnect: DisconnectReconnectMetrics;
};

export type ContinuityGateOutcome = {
  id: string;
  phase: "0" | "3" | "4" | "5" | "6";
  description: string;
  pass: boolean;
  detail: string;
};

export type ContinuityCliOptions = {
  mode: ContinuityMode;
  phases: readonly ("3" | "4" | "5" | "6")[];
  soakCycles: number;
  swiftShader?: boolean;
  reportOut?: string | undefined;
};

// CPU WebGL on shared runners can take 0.4–1.5 s per frame, with occasional
// 2 s stalls. Input latency also includes a real draw. Keep a finite stall
// limit for both measurements without changing hardware rendering budgets.
const SOFTWARE_TIMING_MS = { medianMs: 1_500, p95Ms: 2_000, worstMs: 3_000 };

export function isSoftwareRenderer(renderer: string | null): boolean {
  return /swiftshader|llvmpipe|softpipe|software|basic render/i.test(renderer ?? "");
}

const ALL_STRICT_PHASES: readonly ("3" | "4" | "5" | "6")[] = ["3", "4", "5", "6"];

export function parseContinuityCliArgs(argv: readonly string[]): ContinuityCliOptions {
  let mode: ContinuityMode = "baseline";
  const selectedPhases = new Set<"3" | "4" | "5" | "6">();
  let explicitPhase = false;
  let soakCycles = 50;
  let swiftShader = false;
  let reportOut: string | undefined;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]!;
    if (arg === "--baseline") {
      mode = "baseline";
    } else if (arg === "--strict") {
      mode = "strict";
    } else if (arg === "--swiftshader") {
      swiftShader = true;
    } else if (arg === "--all") {
      explicitPhase = true;
      for (const p of ALL_STRICT_PHASES) selectedPhases.add(p);
    } else if (arg.startsWith("--phase=")) {
      explicitPhase = true;
      const raw = arg.slice("--phase=".length).trim();
      for (const token of raw.split(",")) {
        const value = token.trim();
        if (value === "all") {
          for (const p of ALL_STRICT_PHASES) selectedPhases.add(p);
        } else if (value === "3" || value === "4" || value === "5" || value === "6") {
          selectedPhases.add(value);
        } else {
          throw new Error(`Unsupported --phase value: "${value}". Expected 3, 4, 5, 6, or all.`);
        }
      }
    } else if (arg.startsWith("--soak-cycles=")) {
      const parsed = Number(arg.slice("--soak-cycles=".length));
      if (!Number.isInteger(parsed) || parsed < 1 || parsed > 500) {
        throw new Error(`Invalid --soak-cycles value: "${arg}". Expected integer 1..500.`);
      }
      soakCycles = parsed;
    } else if (arg.startsWith("--report-out=")) {
      const value = arg.slice("--report-out=".length).trim();
      if (!value) {
        throw new Error(`Invalid --report-out value: "${arg}". Expected non-empty file path.`);
      }
      reportOut = value;
    } else if (arg === "--") {
      continue;
    } else if (arg.startsWith("--")) {
      throw new Error(`Unknown CLI flag: "${arg}"`);
    }
  }

  if (mode === "strict" && !explicitPhase) {
    for (const p of ALL_STRICT_PHASES) selectedPhases.add(p);
  }

  return {
    mode,
    phases: ALL_STRICT_PHASES.filter((p) => selectedPhases.has(p)),
    soakCycles,
    ...(swiftShader ? { swiftShader } : {}),
    ...(reportOut ? { reportOut } : {}),
  };
}

export function summarizeDistributionMs(values: readonly number[]): TimingDistributionMs {
  const finite = values
    .filter((v) => Number.isFinite(v) && v >= 0)
    .sort((a, b) => a - b);
  if (finite.length === 0) {
    return { samples: 0, medianMs: 0, p95Ms: 0, worstMs: 0 };
  }
  const at = (fraction: number) => {
    const idx = Math.min(finite.length - 1, Math.floor((finite.length - 1) * fraction));
    return Number((finite[idx] ?? 0).toFixed(2));
  };
  return {
    samples: finite.length,
    medianMs: at(0.5),
    p95Ms: at(0.95),
    worstMs: Number((finite[finite.length - 1] ?? 0).toFixed(2)),
  };
}

export function evaluateContinuityReport(
  report: CardContinuityReport,
  options: Pick<ContinuityCliOptions, "mode" | "phases" | "soakCycles">,
): ContinuityGateOutcome[] {
  const outcomes: ContinuityGateOutcome[] = [];
  const push = (
    id: string,
    phase: ContinuityGateOutcome["phase"],
    description: string,
    pass: boolean,
    detail: string,
  ) => {
    outcomes.push({ id, phase, description, pass, detail });
  };

  if (options.mode === "baseline") {
    const {
      handHoverSweep,
      battlefieldHover,
      cardInspection,
      graveyardBrowseInspect,
      libraryOpenScrub,
      dragCastStackResolve,
    } = report;

    push(
      "baseline.hand-hover.rebuilds-detected",
      "0",
      "Hand hover sweep detects full scene rebuilds bypassing hover fast path",
      handHoverSweep.cardsSwept >= 7 &&
        handHoverSweep.fullSceneRebuildsDelta > 0 &&
        handHoverSweep.frameTimesMs.samples > 0,
      `cardsSwept=${handHoverSweep.cardsSwept}, fullSceneRebuilds=${handHoverSweep.fullSceneRebuildsDelta}, hoverFastPath=${handHoverSweep.hoverFastPathUpdatesDelta}, frameMedianMs=${handHoverSweep.frameTimesMs.medianMs}`,
    );

    push(
      "baseline.battlefield-hover.html-overlay-detected",
      "0",
      "Battlefield hover detects delayed HTML overlay preview image spawn",
      battlefieldHover.actorInstanceIdBefore !== null &&
        battlefieldHover.htmlPreviewImgSpawned,
      `target=${battlefieldHover.targetHandle}, actorId=${battlefieldHover.actorInstanceIdBefore}, htmlPreviewImgSpawned=${battlefieldHover.htmlPreviewImgSpawned}, delayMs=${battlefieldHover.htmlPreviewDelayMs}`,
    );

    push(
      "baseline.inspect.click-replacement-detected",
      "0",
      "Click inspection detects 3D actor hiding and overlay replacement mount",
      cardInspection.clickInspect.actorInstanceIdBefore !== null &&
        !cardInspection.clickInspect.actorVisibleDuringInspect &&
        cardInspection.clickInspect.overlayDialogMounted &&
        cardInspection.clickInspect.zoomCardMounted,
      `actorId=${cardInspection.clickInspect.actorInstanceIdBefore}, visibleDuringInspect=${cardInspection.clickInspect.actorVisibleDuringInspect}, overlayDialog=${cardInspection.clickInspect.overlayDialogMounted}, zoomCard=${cardInspection.clickInspect.zoomCardMounted}`,
    );

    push(
      "baseline.inspect.foil-stage-allocation-detected",
      "0",
      "Foil card inspection detects standalone foil-card-stage allocation",
      cardInspection.clickInspect.foilStageCreatedDelta > 0 ||
        cardInspection.soak50Cycles.foilStageCreatedDelta > 0,
      `clickFoilStages=${cardInspection.clickInspect.foilStageCreatedDelta}, soakFoilStages=${cardInspection.soak50Cycles.foilStageCreatedDelta}`,
    );

    push(
      "baseline.inspect.keyboard-replacement-detected",
      "0",
      "Keyboard inspection detects 3D actor hiding and overlay replacement mount",
      cardInspection.keyboardInspect.actorInstanceIdBefore !== null &&
        !cardInspection.keyboardInspect.actorVisibleDuringInspect &&
        cardInspection.keyboardInspect.overlayDialogMounted &&
        cardInspection.keyboardInspect.zoomCardMounted,
      `actorId=${cardInspection.keyboardInspect.actorInstanceIdBefore}, visibleDuringInspect=${cardInspection.keyboardInspect.actorVisibleDuringInspect}, overlayDialog=${cardInspection.keyboardInspect.overlayDialogMounted}`,
    );

    push(
      "baseline.inspect.soak-completed",
      "0",
      `Inspection soak completes ${options.soakCycles} open/close cycles and captures resource deltas`,
      cardInspection.soak50Cycles.cyclesCompleted === options.soakCycles &&
        cardInspection.soak50Cycles.foilStageActiveAfter === 0,
      `cycles=${cardInspection.soak50Cycles.cyclesCompleted}/${options.soakCycles}, foilCreated=${cardInspection.soak50Cycles.foilStageCreatedDelta}, foilDisposed=${cardInspection.soak50Cycles.foilStageDisposedDelta}, memDelta={geo:${cardInspection.soak50Cycles.geometriesDelta},mat:${cardInspection.soak50Cycles.materialsDelta},tex:${cardInspection.soak50Cycles.texturesDelta}}`,
    );

    push(
      "baseline.graveyard.dialog-close-reopen-detected",
      "0",
      "Graveyard browse -> inspect detects FoldedStackBrowser DOM dialog closing and reopening",
      graveyardBrowseInspect.foldedStackDialogMounted &&
        graveyardBrowseInspect.pileDialogClosedDuringInspect &&
        graveyardBrowseInspect.pileDialogReopenedAfterInspect &&
        graveyardBrowseInspect.inspectOverlayMounted,
      `foldedDialog=${graveyardBrowseInspect.foldedStackDialogMounted}, closedDuringInspect=${graveyardBrowseInspect.pileDialogClosedDuringInspect}, reopenedAfter=${graveyardBrowseInspect.pileDialogReopenedAfterInspect}`,
    );

    push(
      "baseline.library.gpu-readback-detected",
      "0",
      "Library open detects synchronous GPU readback and data URL encode",
      libraryOpenScrub.foldedStackDialogMounted &&
        libraryOpenScrub.gpuReadbackCountDelta > 0 &&
        libraryOpenScrub.dataUrlEncodeCountDelta > 0 &&
        libraryOpenScrub.scrubCompleted &&
        libraryOpenScrub.hiddenCardsConcealed,
      `readbacks=${libraryOpenScrub.gpuReadbackCountDelta}, readbackMs=${libraryOpenScrub.gpuReadbackTotalMsDelta}, encodes=${libraryOpenScrub.dataUrlEncodeCountDelta}, scrubSteps=${libraryOpenScrub.scrubSteps}`,
    );

    push(
      "baseline.cast-stack-resolve.replacement-detected",
      "0",
      "Drag & cast -> stack -> resolve detects DOM replacements and broken hand actor continuity",
      dragCastStackResolve.handActorInstanceId !== null &&
        dragCastStackResolve.domCastSourceMounted &&
        dragCastStackResolve.domCompactSpellStackMounted &&
        !dragCastStackResolve.originatingActorSurvivedToDestination,
      `handActorId=${dragCastStackResolve.handActorInstanceId}, resolvedActorId=${dragCastStackResolve.resolvedActorInstanceId}, domCast=${dragCastStackResolve.domCastSourceMounted}, domStack=${dragCastStackResolve.domCompactSpellStackMounted}, disposedOnCasting=${dragCastStackResolve.handActorDisposedOnCasting}`,
    );

    return outcomes;
  }

  const activePhases = new Set(options.phases);

  if (activePhases.has("3")) {
    const { handHoverSweep, battlefieldHover, cardInspection } = report;
    const frameBudget = report.isSoftwareRenderer
      ? SOFTWARE_TIMING_MS
      : { medianMs: 20, p95Ms: 35, worstMs: 75 };
    const inputBudget = report.isSoftwareRenderer
      ? SOFTWARE_TIMING_MS
      : { p95Ms: 60, worstMs: 120 };
    const frames = handHoverSweep.frameTimesMs;
    const inputLat = handHoverSweep.inputToRenderLatencyMs;
    const rapidLat = handHoverSweep.rapidSweepInputToRenderLatencyMs;
    const frameBudgetOk =
      frames.samples > 0 &&
      frames.medianMs <= frameBudget.medianMs &&
      frames.p95Ms <= frameBudget.p95Ms &&
      frames.worstMs <= frameBudget.worstMs;
    const inputBudgetOk =
      inputLat.samples >= 7 &&
      inputLat.p95Ms <= inputBudget.p95Ms &&
      inputLat.worstMs <= inputBudget.worstMs;
    // In a 12-sample rapid sweep, two inputs waiting for a second SwiftShader
    // draw can set p95. Allow that tail up to the existing stall cap, while
    // keeping the typical input within the ordinary input latency budget.
    const rapidSweepBudgetOk =
      rapidLat !== undefined &&
      rapidLat.samples >= 7 &&
      (report.isSoftwareRenderer
        ? rapidLat.medianMs <= inputBudget.p95Ms && rapidLat.p95Ms <= inputBudget.worstMs
        : rapidLat.p95Ms <= inputBudget.p95Ms) &&
      rapidLat.worstMs <= inputBudget.worstMs;

    push(
      "strict.phase3.single-webgl2-context",
      "3",
      "Zero additional WebGL2 contexts created during gameplay interactions and zero context loss",
      report.webgl2ContextsDelta === 0 && report.webgl2ContextLost === false,
      `webgl2ContextsDelta=${String(report.webgl2ContextsDelta ?? "missing")}, contextLost=${String(report.webgl2ContextLost ?? "missing")}`,
    );

    push(
      "strict.phase3.hand-hover-zero-rebuilds",
      "3",
      "Hand hover sweep uses hover fast path with zero full scene rebuilds, zero actor churn, and within frame-time & input-latency budgets",
      handHoverSweep.cardsSwept >= 7 &&
        handHoverSweep.fullSceneRebuildsDelta === 0 &&
        handHoverSweep.hoverFastPathUpdatesDelta >= handHoverSweep.cardsSwept &&
        handHoverSweep.actorsCreatedDelta === 0 &&
        handHoverSweep.actorsDisposedDelta === 0 &&
        frameBudgetOk &&
        inputBudgetOk &&
        rapidSweepBudgetOk,
      `rebuilds=${handHoverSweep.fullSceneRebuildsDelta}, fastPath=${handHoverSweep.hoverFastPathUpdatesDelta}, actorsCreated=${handHoverSweep.actorsCreatedDelta}, actorsDisposed=${handHoverSweep.actorsDisposedDelta}, frameMs={n:${frames.samples},med:${frames.medianMs},p95:${frames.p95Ms},worst:${frames.worstMs}}, inputMs={n:${inputLat.samples},med:${inputLat.medianMs},p95:${inputLat.p95Ms},worst:${inputLat.worstMs}}, rapidMs=${rapidLat ? `{n:${rapidLat.samples},med:${rapidLat.medianMs},p95:${rapidLat.p95Ms},worst:${rapidLat.worstMs}}` : "missing"}`,
    );

    push(
      "strict.phase3.mid-lift-interruption",
      "3",
      "Interrupting a lifting card mid-lift (hand hover & foreground inspect) reverses smoothly from live pose with same actorInstanceId",
      report.midLiftInterruption.handHover.actorInstanceIdBefore !== null &&
        report.midLiftInterruption.handHover.actorInstanceIdBefore ===
          report.midLiftInterruption.handHover.actorInstanceIdDuring &&
        report.midLiftInterruption.handHover.actorInstanceIdBefore ===
          report.midLiftInterruption.handHover.actorInstanceIdAfter &&
        report.midLiftInterruption.handHover.materialInstanceIdBefore !== null &&
        report.midLiftInterruption.handHover.materialInstanceIdBefore ===
          report.midLiftInterruption.handHover.materialInstanceIdAfter &&
        report.midLiftInterruption.handHover.midAirY >
          report.midLiftInterruption.handHover.restingY + 0.004 &&
        report.midLiftInterruption.handHover.firstReverseY >
          report.midLiftInterruption.handHover.restingY + 0.002 &&
        report.midLiftInterruption.handHover.midAirSpeed > 0 &&
        report.midLiftInterruption.handHover.firstReverseSpeed > 0 &&
        Math.abs(
          report.midLiftInterruption.handHover.settledY -
            report.midLiftInterruption.handHover.restingY,
        ) < 0.02 &&
        report.midLiftInterruption.handHover.reversedFromLivePoseWithoutSnap &&
        report.midLiftInterruption.handHover.fullSceneRebuildsDelta === 0 &&
        report.midLiftInterruption.handHover.actorsCreatedDelta === 0 &&
        report.midLiftInterruption.handHover.actorsDisposedDelta === 0 &&
        report.midLiftInterruption.foregroundInspect.actorInstanceIdBefore !== null &&
        report.midLiftInterruption.foregroundInspect.actorInstanceIdBefore ===
          report.midLiftInterruption.foregroundInspect.actorInstanceIdDuring &&
        report.midLiftInterruption.foregroundInspect.actorInstanceIdBefore ===
          report.midLiftInterruption.foregroundInspect.actorInstanceIdAfter &&
        report.midLiftInterruption.foregroundInspect.materialInstanceIdBefore !== null &&
        report.midLiftInterruption.foregroundInspect.materialInstanceIdBefore ===
          report.midLiftInterruption.foregroundInspect.materialInstanceIdAfter &&
        report.midLiftInterruption.foregroundInspect.midAirSpeed > 0 &&
        report.midLiftInterruption.foregroundInspect.inspectReturningOnFirstReverse &&
        report.midLiftInterruption.foregroundInspect.firstReverseSpeed > 0 &&
        report.midLiftInterruption.foregroundInspect.firstReverseScale >
          report.midLiftInterruption.foregroundInspect.settledScale + 0.01 &&
        report.midLiftInterruption.foregroundInspect.visibleThroughout &&
        report.midLiftInterruption.foregroundInspect.reversedFromLivePoseWithoutSnap &&
        report.midLiftInterruption.foregroundInspect.actorsCreatedDelta === 0 &&
        report.midLiftInterruption.foregroundInspect.actorsDisposedDelta === 0,
      `hand={actor:${report.midLiftInterruption.handHover.actorInstanceIdBefore}->${report.midLiftInterruption.handHover.actorInstanceIdAfter},y:${report.midLiftInterruption.handHover.restingY}->${report.midLiftInterruption.handHover.midAirY}->${report.midLiftInterruption.handHover.firstReverseY}->${report.midLiftInterruption.handHover.settledY},revSpd:${report.midLiftInterruption.handHover.firstReverseSpeed}}, inspect={actor:${report.midLiftInterruption.foregroundInspect.actorInstanceIdBefore}->${report.midLiftInterruption.foregroundInspect.actorInstanceIdAfter},ret:${report.midLiftInterruption.foregroundInspect.inspectReturningOnFirstReverse},scale:${report.midLiftInterruption.foregroundInspect.midAirScale}->${report.midLiftInterruption.foregroundInspect.firstReverseScale}->${report.midLiftInterruption.foregroundInspect.settledScale},revSpd:${report.midLiftInterruption.foregroundInspect.firstReverseSpeed}}`,
    );

    push(
      "strict.phase3.battlefield-hover-physical-lift",
      "3",
      "Battlefield hover lifts the existing 3D actor with zero HTML overlay preview image",
      !battlefieldHover.htmlPreviewImgSpawned &&
        battlefieldHover.fullSceneRebuildsDelta === 0 &&
        battlefieldHover.actorInstanceIdBefore !== null &&
        battlefieldHover.actorInstanceIdBefore === battlefieldHover.actorInstanceIdAfter &&
        battlefieldHover.actorVisibleDuringHover &&
        battlefieldHover.actorRaisedDuringHover,
      `htmlImg=${battlefieldHover.htmlPreviewImgSpawned}, rebuilds=${battlefieldHover.fullSceneRebuildsDelta}, actorBefore=${battlefieldHover.actorInstanceIdBefore}, actorAfter=${battlefieldHover.actorInstanceIdAfter}, raised=${battlefieldHover.actorRaisedDuringHover}`,
    );

    push(
      "strict.phase3.click-inspect-actor-continuity",
      "3",
      "Click inspection moves the existing visible 3D actor with same material and zero overlay/foil stage allocation",
      cardInspection.clickInspect.actorInstanceIdBefore !== null &&
        cardInspection.clickInspect.actorVisibleDuringInspect &&
        cardInspection.clickInspect.actorInstanceIdBefore ===
          cardInspection.clickInspect.actorInstanceIdAfterClose &&
        cardInspection.clickInspect.actorMaterialIdBefore !== null &&
        cardInspection.clickInspect.actorMaterialIdBefore ===
          cardInspection.clickInspect.actorMaterialIdAfterClose &&
        !cardInspection.clickInspect.zoomCardMounted &&
        cardInspection.clickInspect.foilStageCreatedDelta === 0,
      `visible=${cardInspection.clickInspect.actorVisibleDuringInspect}, actor=${cardInspection.clickInspect.actorInstanceIdBefore}->${cardInspection.clickInspect.actorInstanceIdAfterClose}, mat=${cardInspection.clickInspect.actorMaterialIdBefore}->${cardInspection.clickInspect.actorMaterialIdAfterClose}, zoomCard=${cardInspection.clickInspect.zoomCardMounted}, foilStages=${cardInspection.clickInspect.foilStageCreatedDelta}`,
    );

    push(
      "strict.phase3.foil-battlefield-inspect",
      "3",
      "Inspecting a foil battlefield permanent preserves exact printing, live foil lease, actorInstanceId, materialInstanceId, and creates zero foil stages",
      cardInspection.foilBattlefieldInspect.actorInstanceIdBefore !== null &&
        cardInspection.foilBattlefieldInspect.actorInstanceIdBefore ===
          cardInspection.foilBattlefieldInspect.actorInstanceIdDuring &&
        cardInspection.foilBattlefieldInspect.actorInstanceIdBefore ===
          cardInspection.foilBattlefieldInspect.actorInstanceIdAfterClose &&
        cardInspection.foilBattlefieldInspect.actorMaterialIdBefore !== null &&
        cardInspection.foilBattlefieldInspect.actorMaterialIdBefore ===
          cardInspection.foilBattlefieldInspect.actorMaterialIdDuring &&
        cardInspection.foilBattlefieldInspect.actorMaterialIdBefore ===
          cardInspection.foilBattlefieldInspect.actorMaterialIdAfterClose &&
        cardInspection.foilBattlefieldInspect.faceSourceKeyBefore.length > 0 &&
        !cardInspection.foilBattlefieldInspect.faceSourceKeyBefore.startsWith("text:") &&
        cardInspection.foilBattlefieldInspect.faceSourceKeyBefore ===
          cardInspection.foilBattlefieldInspect.faceSourceKeyDuring &&
        cardInspection.foilBattlefieldInspect.hasFoilLeaseBefore &&
        cardInspection.foilBattlefieldInspect.hasFoilLeaseDuring &&
        cardInspection.foilBattlefieldInspect.hasFoilLeaseAfterClose &&
        cardInspection.foilBattlefieldInspect.actorVisibleDuringInspect &&
        cardInspection.foilBattlefieldInspect.enteredForegroundSpace &&
        !cardInspection.foilBattlefieldInspect.zoomCardMounted &&
        cardInspection.foilBattlefieldInspect.foilStageCreatedDelta === 0 &&
        cardInspection.foilBattlefieldInspect.actorsCreatedDelta === 0 &&
        cardInspection.foilBattlefieldInspect.actorsDisposedDelta === 0,
      `actor=${cardInspection.foilBattlefieldInspect.actorInstanceIdBefore}->${cardInspection.foilBattlefieldInspect.actorInstanceIdDuring}->${cardInspection.foilBattlefieldInspect.actorInstanceIdAfterClose}, mat=${cardInspection.foilBattlefieldInspect.actorMaterialIdBefore}->${cardInspection.foilBattlefieldInspect.actorMaterialIdAfterClose}, foilLease=${cardInspection.foilBattlefieldInspect.hasFoilLeaseBefore}/${cardInspection.foilBattlefieldInspect.hasFoilLeaseDuring}/${cardInspection.foilBattlefieldInspect.hasFoilLeaseAfterClose}, foilStages=${cardInspection.foilBattlefieldInspect.foilStageCreatedDelta}`,
    );

    push(
      "strict.phase3.tapped-permanent-inspect",
      "3",
      "Inspecting a tapped battlefield permanent transitions smoothly from tapped resting orientation to upright foreground inspection and back to tapped orientation with same actor/material",
      cardInspection.tappedPermanentInspect.actorInstanceIdBefore !== null &&
        cardInspection.tappedPermanentInspect.actorInstanceIdBefore ===
          cardInspection.tappedPermanentInspect.actorInstanceIdDuring &&
        cardInspection.tappedPermanentInspect.actorInstanceIdBefore ===
          cardInspection.tappedPermanentInspect.actorInstanceIdAfterClose &&
        cardInspection.tappedPermanentInspect.actorMaterialIdBefore !== null &&
        cardInspection.tappedPermanentInspect.actorMaterialIdBefore ===
          cardInspection.tappedPermanentInspect.actorMaterialIdDuring &&
        cardInspection.tappedPermanentInspect.actorMaterialIdBefore ===
          cardInspection.tappedPermanentInspect.actorMaterialIdAfterClose &&
        Math.abs(cardInspection.tappedPermanentInspect.restingRotateDegBefore ?? 0) >= 75 &&
        cardInspection.tappedPermanentInspect.restingAbsRotationZBefore > 1.0 &&
        cardInspection.tappedPermanentInspect.inspectAbsRotationZDuring < 0.35 &&
        cardInspection.tappedPermanentInspect.restoredAbsRotationZAfterClose > 1.0 &&
        cardInspection.tappedPermanentInspect.enteredForegroundSpace &&
        cardInspection.tappedPermanentInspect.returnedToWorldSpace &&
        cardInspection.tappedPermanentInspect.actorVisibleDuringInspect &&
        !cardInspection.tappedPermanentInspect.zoomCardMounted &&
        cardInspection.tappedPermanentInspect.foilStageCreatedDelta === 0 &&
        cardInspection.tappedPermanentInspect.actorsCreatedDelta === 0 &&
        cardInspection.tappedPermanentInspect.actorsDisposedDelta === 0,
      `actor=${cardInspection.tappedPermanentInspect.actorInstanceIdBefore}->${cardInspection.tappedPermanentInspect.actorInstanceIdDuring}->${cardInspection.tappedPermanentInspect.actorInstanceIdAfterClose}, rotZ=${cardInspection.tappedPermanentInspect.restingAbsRotationZBefore}->${cardInspection.tappedPermanentInspect.inspectAbsRotationZDuring}->${cardInspection.tappedPermanentInspect.restoredAbsRotationZAfterClose}`,
    );

    push(
      "strict.phase3.keyboard-inspect-actor-continuity",
      "3",
      "Keyboard inspection preserves the existing visible 3D actor with zero overlay/foil stage allocation",
      cardInspection.keyboardInspect.actorInstanceIdBefore !== null &&
        cardInspection.keyboardInspect.actorVisibleDuringInspect &&
        !cardInspection.keyboardInspect.zoomCardMounted &&
        cardInspection.keyboardInspect.foilStageCreatedDelta === 0,
      `visible=${cardInspection.keyboardInspect.actorVisibleDuringInspect}, zoomCard=${cardInspection.keyboardInspect.zoomCardMounted}, foilStages=${cardInspection.keyboardInspect.foilStageCreatedDelta}`,
    );

    push(
      "strict.phase3.inspect-soak-resource-stability",
      "3",
      `${options.soakCycles}-cycle inspection soak allocates zero extra foil stages/actors and shows no sustained WebGL memory growth`,
      cardInspection.soak50Cycles.cyclesCompleted === options.soakCycles &&
        cardInspection.soak50Cycles.foilStageCreatedDelta === 0 &&
        cardInspection.soak50Cycles.actorsCreatedDelta === 0 &&
        cardInspection.soak50Cycles.actorsDisposedDelta === 0 &&
        cardInspection.soak50Cycles.geometriesAfterWarmupDelta <= 0 &&
        cardInspection.soak50Cycles.materialsAfterWarmupDelta <= 0 &&
        cardInspection.soak50Cycles.texturesAfterWarmupDelta <= 0,
      `foilCreated=${cardInspection.soak50Cycles.foilStageCreatedDelta}, actorsCreated=${cardInspection.soak50Cycles.actorsCreatedDelta}, postWarmupDelta={geo:${cardInspection.soak50Cycles.geometriesAfterWarmupDelta},mat:${cardInspection.soak50Cycles.materialsAfterWarmupDelta},tex:${cardInspection.soak50Cycles.texturesAfterWarmupDelta}}`,
    );
  }

  if (activePhases.has("4")) {
    const { graveyardBrowseInspect, libraryOpenScrub } = report;

    push(
      "strict.phase4.graveyard-physical-fan",
      "4",
      "Graveyard browse -> inspect emerges from the board pile as a physical 3D fan with no FoldedStackBrowser dialog or inspect close/reopen and preserves exact pile actorInstanceId",
      !graveyardBrowseInspect.foldedStackDialogMounted &&
        !graveyardBrowseInspect.pileDialogClosedDuringInspect &&
        !graveyardBrowseInspect.inspectOverlayMounted &&
        graveyardBrowseInspect.graveyardActorCount >= 3 &&
        graveyardBrowseInspect.inspectedActorPreserved &&
        graveyardBrowseInspect.emergedFromBoardPile === true,
      `foldedDialog=${graveyardBrowseInspect.foldedStackDialogMounted}, closedDuringInspect=${graveyardBrowseInspect.pileDialogClosedDuringInspect}, inspectOverlay=${graveyardBrowseInspect.inspectOverlayMounted}, gyActors=${graveyardBrowseInspect.graveyardActorCount}, actorPreserved=${graveyardBrowseInspect.inspectedActorPreserved}, emergedFromPile=${String(graveyardBrowseInspect.emergedFromBoardPile ?? "missing")}`,
    );

    // Scrubbing 40 cards took 1.8 s per frame on a two-vCPU SwiftShader
    // runner. Keep the lighter hand hover and input budgets separate.
    const scrubFrameBudget = report.isSoftwareRenderer
      ? { medianMs: 2_500, p95Ms: 3_000, worstMs: 3_500 }
      : { medianMs: 24, p95Ms: 40, worstMs: 85 };
    const scrubFramesOk =
      libraryOpenScrub.scrubFrameTimesMs !== undefined &&
      libraryOpenScrub.scrubFrameTimesMs.samples > 0 &&
      libraryOpenScrub.scrubFrameTimesMs.medianMs <= scrubFrameBudget.medianMs &&
      libraryOpenScrub.scrubFrameTimesMs.p95Ms <= scrubFrameBudget.p95Ms &&
      libraryOpenScrub.scrubFrameTimesMs.worstMs <= scrubFrameBudget.worstMs;

    push(
      "strict.phase4.library-zero-gpu-readback",
      "4",
      "Library open & scrub (40+ cards) incurs zero GPU readbacks, zero data URL encodes, smooth scrub frames, no FoldedStackBrowser dialog, and preserves concealment",
      !libraryOpenScrub.foldedStackDialogMounted &&
        libraryOpenScrub.gpuReadbackCountDelta === 0 &&
        libraryOpenScrub.dataUrlEncodeCountDelta === 0 &&
        libraryOpenScrub.scrubCompleted &&
        libraryOpenScrub.scrubSteps >= 5 &&
        libraryOpenScrub.hiddenCardsConcealed &&
        libraryOpenScrub.libraryCardCount >= 40 &&
        libraryOpenScrub.scrubActorsMoved === true &&
        scrubFramesOk,
      `foldedDialog=${libraryOpenScrub.foldedStackDialogMounted}, readbacks=${libraryOpenScrub.gpuReadbackCountDelta}, encodes=${libraryOpenScrub.dataUrlEncodeCountDelta}, concealed=${libraryOpenScrub.hiddenCardsConcealed}, cards=${libraryOpenScrub.libraryCardCount}, scrubSteps=${libraryOpenScrub.scrubSteps}, actorsMoved=${String(libraryOpenScrub.scrubActorsMoved ?? "missing")}, scrubFrames=${libraryOpenScrub.scrubFrameTimesMs ? JSON.stringify(libraryOpenScrub.scrubFrameTimesMs) : "missing"}`,
    );
  }

  if (activePhases.has("5")) {
    const {
      dragCastStackResolve,
      castWhileStackOccupied,
      immediateServerCast,
      cancelTargetedSpell,
    } = report;

    push(
      "strict.phase5.casting-and-stack-continuity",
      "5",
      "Delayed server response: drag & cast -> stack preserves the originating 3D hand actor with responsive table input and zero CastSource/CompactSpellStack DOM replacements",
      !dragCastStackResolve.domCastSourceMounted &&
        !dragCastStackResolve.domCompactSpellStackMounted &&
        dragCastStackResolve.handActorSurvivedDuringCasting &&
        dragCastStackResolve.handActorSurvivedOnStack &&
        dragCastStackResolve.inputResponsiveWhileHeld === true,
      `domCast=${dragCastStackResolve.domCastSourceMounted}, domStack=${dragCastStackResolve.domCompactSpellStackMounted}, survivedCasting=${dragCastStackResolve.handActorSurvivedDuringCasting}, survivedStack=${dragCastStackResolve.handActorSurvivedOnStack}, responsiveWhileHeld=${String(dragCastStackResolve.inputResponsiveWhileHeld ?? "missing")}`,
    );

    push(
      "strict.phase5.immediate-server-cast",
      "5",
      "Immediate server response accepts spell straight to Stack with exact actorInstanceId, zero teleport, and zero duplicate actors",
      immediateServerCast.handActorInstanceId !== null &&
        immediateServerCast.handActorInstanceId ===
          immediateServerCast.stackActorInstanceId &&
        immediateServerCast.handActorMaterialId !== null &&
        immediateServerCast.handActorMaterialId ===
          immediateServerCast.stackActorMaterialId &&
        immediateServerCast.matchingActorCountOnStack === 1 &&
        !immediateServerCast.domCastSourceMounted &&
        !immediateServerCast.domCompactSpellStackMounted &&
        immediateServerCast.actorsDisposedDelta === 0,
      `actor=${immediateServerCast.handActorInstanceId}->${immediateServerCast.stackActorInstanceId}, mat=${immediateServerCast.handActorMaterialId}->${immediateServerCast.stackActorMaterialId}, matchingOnStack=${immediateServerCast.matchingActorCountOnStack}, disposed=${immediateServerCast.actorsDisposedDelta}`,
    );

    push(
      "strict.phase5.cast-while-stack-occupied",
      "5",
      "Casting while another spell is on the stack preserves exact actorInstanceId & materialInstanceId for BOTH existing and newly cast spells across rotated stack handles",
      castWhileStackOccupied.existingActorInstanceIdBefore !== null &&
        castWhileStackOccupied.existingActorInstanceIdBefore ===
          castWhileStackOccupied.existingActorInstanceIdAfter &&
        castWhileStackOccupied.existingMaterialIdBefore !== null &&
        castWhileStackOccupied.existingMaterialIdBefore ===
          castWhileStackOccupied.existingMaterialIdAfter &&
        castWhileStackOccupied.newSpellActorInstanceIdBefore !== null &&
        castWhileStackOccupied.newSpellActorInstanceIdBefore ===
          castWhileStackOccupied.newSpellActorInstanceIdOnStack &&
        castWhileStackOccupied.newSpellMaterialIdBefore !== null &&
        castWhileStackOccupied.newSpellMaterialIdBefore ===
          castWhileStackOccupied.newSpellMaterialIdOnStack &&
        castWhileStackOccupied.physicalStackCountAfter === 2 &&
        !castWhileStackOccupied.domCompactSpellStackMounted &&
        castWhileStackOccupied.actorsDisposedDelta === 0,
      `existing=${castWhileStackOccupied.existingActorInstanceIdBefore}->${castWhileStackOccupied.existingActorInstanceIdAfter}, new=${castWhileStackOccupied.newSpellActorInstanceIdBefore}->${castWhileStackOccupied.newSpellActorInstanceIdOnStack}, stackCount=${castWhileStackOccupied.physicalStackCountAfter}, disposed=${castWhileStackOccupied.actorsDisposedDelta}`,
    );

    push(
      "strict.phase5.cancel-targeted-spell",
      "5",
      "Cancelling a targeted spell returns the exact originating 3D actor smoothly to its source hand slot with zero actor disposal",
      cancelTargetedSpell.handActorInstanceIdBefore !== null &&
        cancelTargetedSpell.handActorInstanceIdBefore ===
          cancelTargetedSpell.castingActorInstanceId &&
        cancelTargetedSpell.handActorInstanceIdBefore ===
          cancelTargetedSpell.restoredActorInstanceId &&
        cancelTargetedSpell.handActorMaterialIdBefore !== null &&
        cancelTargetedSpell.handActorMaterialIdBefore ===
          cancelTargetedSpell.castingActorMaterialId &&
        cancelTargetedSpell.handActorMaterialIdBefore ===
          cancelTargetedSpell.restoredActorMaterialId &&
        cancelTargetedSpell.castingEnteredForeground &&
        !cancelTargetedSpell.domCastSourceMounted &&
        cancelTargetedSpell.restoredToHandZone &&
        cancelTargetedSpell.actorsDisposedDelta === 0,
      `actor=${cancelTargetedSpell.handActorInstanceIdBefore}->${cancelTargetedSpell.castingActorInstanceId}->${cancelTargetedSpell.restoredActorInstanceId}, fg=${cancelTargetedSpell.castingEnteredForeground}, restoredHand=${cancelTargetedSpell.restoredToHandZone}, disposed=${cancelTargetedSpell.actorsDisposedDelta}`,
    );
  }

  if (activePhases.has("6")) {
    const {
      dragCastStackResolve,
      resolveInstant,
      destroyIdenticalCreatures,
      boardWipe,
      replaySeekAndStep,
      disconnectReconnect,
    } = report;

    push(
      "strict.phase6.resolution-actor-continuity",
      "6",
      "Resolved creature arrives on battlefield with the exact same physical actorInstanceId and materialInstanceId",
      dragCastStackResolve.handActorInstanceId !== null &&
        dragCastStackResolve.originatingActorSurvivedToDestination &&
        dragCastStackResolve.handActorInstanceId ===
          dragCastStackResolve.resolvedActorInstanceId &&
        dragCastStackResolve.handActorMaterialId !== null &&
        dragCastStackResolve.handActorMaterialId ===
          dragCastStackResolve.resolvedActorMaterialId,
      `handActorId=${dragCastStackResolve.handActorInstanceId}, resolvedActorId=${dragCastStackResolve.resolvedActorInstanceId}, mat=${dragCastStackResolve.handActorMaterialId}->${dragCastStackResolve.resolvedActorMaterialId}`,
    );

    push(
      "strict.phase6.resolve-instant-to-graveyard",
      "6",
      "Resolved instant travels from Stack to owner's Graveyard with the exact originating actorInstanceId and settles cleanly",
      resolveInstant.originatingActorInstanceId !== null &&
        resolveInstant.travelEventRecorded &&
        resolveInstant.travelActorInstanceId ===
          resolveInstant.originatingActorInstanceId &&
        resolveInstant.travelMaterialId === resolveInstant.originatingMaterialId &&
        resolveInstant.travelReason === "resolve-spell" &&
        resolveInstant.activeTransientTravelAfterSettle === 0 &&
        resolveInstant.graveyardContainsResolvedCard,
      `originActor=${resolveInstant.originatingActorInstanceId}, travelActor=${resolveInstant.travelActorInstanceId}, reason=${resolveInstant.travelReason}, gyUpdated=${resolveInstant.graveyardContainsResolvedCard}, activeTravel=${resolveInstant.activeTransientTravelAfterSettle}`,
    );

    push(
      "strict.phase6.destroy-identical-creatures",
      "6",
      "Destroying identical creatures moves each exact actorInstanceId & VisualCardId to graveyard with zero identity swaps",
      destroyIdenticalCreatures.firstActorInstanceId !== null &&
        destroyIdenticalCreatures.secondActorInstanceId !== null &&
        destroyIdenticalCreatures.firstActorInstanceId !==
          destroyIdenticalCreatures.secondActorInstanceId &&
        destroyIdenticalCreatures.firstVisualId !== null &&
        destroyIdenticalCreatures.secondVisualId !== null &&
        destroyIdenticalCreatures.firstVisualId !==
          destroyIdenticalCreatures.secondVisualId &&
        destroyIdenticalCreatures.firstDestroyedTravelActorId ===
          destroyIdenticalCreatures.firstActorInstanceId &&
        destroyIdenticalCreatures.firstDestroyedTravelVisualId ===
          destroyIdenticalCreatures.firstVisualId &&
        destroyIdenticalCreatures.survivorActorInstanceIdAfterFirst ===
          destroyIdenticalCreatures.secondActorInstanceId &&
        destroyIdenticalCreatures.survivorVisualIdAfterFirst ===
          destroyIdenticalCreatures.secondVisualId &&
        destroyIdenticalCreatures.secondDestroyedTravelActorId ===
          destroyIdenticalCreatures.secondActorInstanceId &&
        destroyIdenticalCreatures.secondDestroyedTravelVisualId ===
          destroyIdenticalCreatures.secondVisualId &&
        destroyIdenticalCreatures.zeroIdentitySwaps,
      `first={actor:${destroyIdenticalCreatures.firstActorInstanceId}->${destroyIdenticalCreatures.firstDestroyedTravelActorId},vid:${destroyIdenticalCreatures.firstVisualId}}, second={actor:${destroyIdenticalCreatures.secondActorInstanceId}->surv:${destroyIdenticalCreatures.survivorActorInstanceIdAfterFirst}->${destroyIdenticalCreatures.secondDestroyedTravelActorId},vid:${destroyIdenticalCreatures.secondVisualId}}`,
    );

    push(
      "strict.phase6.board-wipe-and-pooling",
      "6",
      "Board wipe executes coherent shared-batch destruction with zero leaked actors and live CardActorPool reuse",
      boardWipe.victimCount >= 3 &&
        boardWipe.matchedTravelCount === boardWipe.victimCount &&
        boardWipe.allVictimsSharedBatchId &&
        boardWipe.allVictimActorIdsPreserved &&
        boardWipe.allVictimsClearedFromBoard &&
        boardWipe.activeTransientTravelAfterSettle === 0 &&
        boardWipe.leavingActorCountAfterSettle === 0 &&
        boardWipe.lifecycleEventsDelta > 0 &&
        boardWipe.actorsPooledAfter > 0 &&
        boardWipe.poolReusesAfter > 0 &&
        boardWipe.poolReusesDelta > 0,
      `victims=${boardWipe.matchedTravelCount}/${boardWipe.victimCount}, sharedBatch=${boardWipe.allVictimsSharedBatchId}, cleared=${boardWipe.allVictimsClearedFromBoard}, pooled=${boardWipe.actorsPooledAfter}, poolReuses=${boardWipe.poolReusesAfter}(+${boardWipe.poolReusesDelta})`,
    );

    push(
      "strict.phase6.replay-seek-and-forward-step",
      "6",
      "Replay forward single-step N->N+1 plays real forward continuity while backward seek emits replay-seek with zero invented transitions",
      replaySeekAndStep.initialContinuityMode === "replay-seek" &&
        replaySeekAndStep.forwardStepSentFromSequence !== null &&
        replaySeekAndStep.forwardStepContinuityMode === "forward" &&
        replaySeekAndStep.forwardStepFramesDelta > 0 &&
        replaySeekAndStep.forwardStepTravelOrContinuityObserved &&
        replaySeekAndStep.backwardSeekRequestFired &&
        replaySeekAndStep.backwardSeekSentFromSequence === null &&
        replaySeekAndStep.backwardSeekContinuityMode === "replay-seek" &&
        replaySeekAndStep.backwardSeekResetFramesDelta > 0 &&
        replaySeekAndStep.backwardSeekTransientTravelDelta === 0 &&
        replaySeekAndStep.activeTransientTravelAfterBackwardSeek === 0,
      `init=${replaySeekAndStep.initialContinuityMode}, fwd={from:${replaySeekAndStep.forwardStepSentFromSequence},mode:${replaySeekAndStep.forwardStepContinuityMode},frames:${replaySeekAndStep.forwardStepFramesDelta},obs:${replaySeekAndStep.forwardStepTravelOrContinuityObserved}}, back={req:${replaySeekAndStep.backwardSeekRequestFired},from:${replaySeekAndStep.backwardSeekSentFromSequence},mode:${replaySeekAndStep.backwardSeekContinuityMode},travelDelta:${replaySeekAndStep.backwardSeekTransientTravelDelta}}`,
    );

    push(
      "strict.phase6.disconnect-reconnect-reset",
      "6",
      "Disconnect and reconnect restores clean authoritative presentation via snapshot-reset with zero orphaned or duplicate actors",
      disconnectReconnect.reconnectRequestObserved &&
        disconnectReconnect.reconnectContinuityMode === "snapshot-reset" &&
        disconnectReconnect.resetFramesDelta > 0 &&
        disconnectReconnect.transientTravelDelta === 0 &&
        disconnectReconnect.expectedActiveHandlesCount > 0 &&
        disconnectReconnect.presentAuthoritativeHandlesCount ===
          disconnectReconnect.expectedActiveHandlesCount &&
        disconnectReconnect.orphanedPriorHandlesCount === 0 &&
        disconnectReconnect.duplicateActorInstanceIdsCount === 0,
      `reconnectReq=${disconnectReconnect.reconnectRequestObserved}, mode=${disconnectReconnect.reconnectContinuityMode}, restored=${disconnectReconnect.presentAuthoritativeHandlesCount}/${disconnectReconnect.expectedActiveHandlesCount}, orphaned=${disconnectReconnect.orphanedPriorHandlesCount}, duplicates=${disconnectReconnect.duplicateActorInstanceIdsCount}`,
    );
  }

  return outcomes;
}
