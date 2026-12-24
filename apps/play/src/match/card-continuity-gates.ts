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
  actorsCreatedDelta: number;
  actorsDisposedDelta: number;
};

export type CardContinuityReport = {
  viewport: { width: number; height: number };
  renderer: string | null;
  isSoftwareRenderer: boolean;
  handHoverSweep: HandHoverSweepMetrics;
  battlefieldHover: BattlefieldHoverMetrics;
  cardInspection: {
    clickInspect: ClickInspectMetrics;
    keyboardInspect: KeyboardInspectMetrics;
    soak50Cycles: InspectionSoakMetrics;
  };
  graveyardBrowseInspect: GraveyardBrowseInspectMetrics;
  libraryOpenScrub: LibraryOpenScrubMetrics;
  dragCastStackResolve: DragCastStackResolveMetrics;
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
};

const ALL_STRICT_PHASES: readonly ("3" | "4" | "5" | "6")[] = ["3", "4", "5", "6"];

export function parseContinuityCliArgs(argv: readonly string[]): ContinuityCliOptions {
  let mode: ContinuityMode = "baseline";
  const selectedPhases = new Set<"3" | "4" | "5" | "6">();
  let explicitPhase = false;
  let soakCycles = 50;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]!;
    if (arg === "--baseline") {
      mode = "baseline";
    } else if (arg === "--strict") {
      mode = "strict";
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
      ? { medianMs: 120, p95Ms: 220, worstMs: 350 }
      : { medianMs: 34, p95Ms: 60, worstMs: 120 };
    const frames = handHoverSweep.frameTimesMs;
    const frameBudgetOk =
      frames.samples > 0 &&
      frames.medianMs <= frameBudget.medianMs &&
      frames.p95Ms <= frameBudget.p95Ms &&
      frames.worstMs <= frameBudget.worstMs;

    push(
      "strict.phase3.hand-hover-zero-rebuilds",
      "3",
      "Hand hover sweep uses hover fast path with zero full scene rebuilds, zero actor churn, and within frame-time budget",
      handHoverSweep.cardsSwept >= 7 &&
        handHoverSweep.fullSceneRebuildsDelta === 0 &&
        handHoverSweep.hoverFastPathUpdatesDelta >= handHoverSweep.cardsSwept &&
        handHoverSweep.actorsCreatedDelta === 0 &&
        handHoverSweep.actorsDisposedDelta === 0 &&
        frameBudgetOk,
      `rebuilds=${handHoverSweep.fullSceneRebuildsDelta}, fastPath=${handHoverSweep.hoverFastPathUpdatesDelta}, actorsCreated=${handHoverSweep.actorsCreatedDelta}, actorsDisposed=${handHoverSweep.actorsDisposedDelta}, frameMs={n:${frames.samples},med:${frames.medianMs},p95:${frames.p95Ms},worst:${frames.worstMs}}`,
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
      "Graveyard browse -> inspect uses physical 3D fan with no FoldedStackBrowser dialog or inspect close/reopen",
      !graveyardBrowseInspect.foldedStackDialogMounted &&
        !graveyardBrowseInspect.pileDialogClosedDuringInspect &&
        !graveyardBrowseInspect.inspectOverlayMounted,
      `foldedDialog=${graveyardBrowseInspect.foldedStackDialogMounted}, closedDuringInspect=${graveyardBrowseInspect.pileDialogClosedDuringInspect}, inspectOverlay=${graveyardBrowseInspect.inspectOverlayMounted}`,
    );

    push(
      "strict.phase4.library-zero-gpu-readback",
      "4",
      "Library open & scrub incurs zero GPU readbacks, zero data URL encodes, no FoldedStackBrowser dialog, and preserves concealment",
      !libraryOpenScrub.foldedStackDialogMounted &&
        libraryOpenScrub.gpuReadbackCountDelta === 0 &&
        libraryOpenScrub.dataUrlEncodeCountDelta === 0 &&
        libraryOpenScrub.scrubCompleted &&
        libraryOpenScrub.hiddenCardsConcealed,
      `foldedDialog=${libraryOpenScrub.foldedStackDialogMounted}, readbacks=${libraryOpenScrub.gpuReadbackCountDelta}, encodes=${libraryOpenScrub.dataUrlEncodeCountDelta}, concealed=${libraryOpenScrub.hiddenCardsConcealed}`,
    );
  }

  if (activePhases.has("5")) {
    const { dragCastStackResolve } = report;

    push(
      "strict.phase5.casting-and-stack-continuity",
      "5",
      "Drag & cast -> stack preserves the originating 3D hand actor with zero CastSource/CompactSpellStack DOM replacements",
      !dragCastStackResolve.domCastSourceMounted &&
        !dragCastStackResolve.domCompactSpellStackMounted &&
        dragCastStackResolve.handActorSurvivedDuringCasting &&
        dragCastStackResolve.handActorSurvivedOnStack,
      `domCast=${dragCastStackResolve.domCastSourceMounted}, domStack=${dragCastStackResolve.domCompactSpellStackMounted}, survivedCasting=${dragCastStackResolve.handActorSurvivedDuringCasting}, survivedStack=${dragCastStackResolve.handActorSurvivedOnStack}`,
    );
  }

  if (activePhases.has("6")) {
    const { dragCastStackResolve } = report;

    push(
      "strict.phase6.resolution-actor-continuity",
      "6",
      "Resolved spell arrives at destination with the exact same physical actorInstanceId",
      dragCastStackResolve.handActorInstanceId !== null &&
        dragCastStackResolve.originatingActorSurvivedToDestination &&
        dragCastStackResolve.handActorInstanceId ===
          dragCastStackResolve.resolvedActorInstanceId,
      `handActorId=${dragCastStackResolve.handActorInstanceId}, resolvedActorId=${dragCastStackResolve.resolvedActorInstanceId}, survived=${dragCastStackResolve.originatingActorSurvivedToDestination}`,
    );
  }

  return outcomes;
}
