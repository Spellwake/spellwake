import type { CardActorDiagnosticSnapshot, CardDiagnosticsSnapshot } from "@spellwake/game-scene";

export type LiftTarget =
  | { handle: string; kind: "hand"; restY: number }
  | { handle: string; kind: "inspect" };

type LiftPose = Pick<
  CardActorDiagnosticSnapshot,
  | "actorInstanceId" | "materialInstanceId" | "visible" | "position" | "scale"
  | "velocity" | "raised" | "inspected" | "inspectReturning" | "currentSpace"
>;

/** Playwright serializes this function into the page, so it must be self-contained. */
export function sampleMidLift(
  target: LiftTarget,
  readActor: () => LiftPose | undefined = () => {
    const bridge = (window as Window & {
      __SPELLWAKE_CARD_DIAGNOSTICS__?: { getSnapshot: () => CardDiagnosticsSnapshot };
    }).__SPELLWAKE_CARD_DIAGNOSTICS__;
    return bridge?.getSnapshot().scene?.actorsByKey[target.handle];
  },
  nextFrame: (watch: () => void) => void = (watch) => requestAnimationFrame(watch),
) {
  const mid = readActor();
  if (!mid?.velocity) return null;
  const speed = Math.hypot(mid.velocity.x, mid.velocity.y, mid.velocity.z);
  if (target.kind === "hand") {
    if (!mid.raised || mid.position.y <= target.restY + 0.004 || speed <= 0.005) return null;
  } else if (!mid.inspected || mid.currentSpace !== "foreground" || speed <= 0.01) {
    return null;
  }

  const sample: { mid: LiftPose; firstReverse?: LiftPose | null } = { mid };
  const watch = () => {
    const next = readActor();
    if (target.kind === "hand" ? next?.raised : next?.inspected) {
      nextFrame(watch);
    } else {
      // Stop at the transition even if the actor vanished or snapped to rest.
      sample.firstReverse = next ?? null;
    }
  };
  nextFrame(watch);
  return sample;
}
