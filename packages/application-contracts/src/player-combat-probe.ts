import { z } from "zod";
import { identifierSchema } from "./primitives.ts";
import { playerBasisSchema, playerHandleSchema } from "./player-primitives.ts";
import { playerCommandSchema } from "./player-actions.ts";
import { samePlayerBasis } from "./player-decisions.ts";

export const playerCombatProbeRequestSchema = z.strictObject({
  viewerSeatId: identifierSchema,
  command: playerCommandSchema.refine(({ action }) =>
    action.kind === "choose" &&
      (action.response.kind === "attackers" || action.response.kind === "blockers")),
});
export type PlayerCombatProbeRequest = z.infer<typeof playerCombatProbeRequestSchema>;

export const playerCombatProbeSchema = z.strictObject({
  viewerSeatId: identifierSchema,
  basis: playerBasisSchema,
  decision: playerHandleSchema,
  requestId: identifierSchema,
  canSubmit: z.boolean(),
});
export type PlayerCombatProbe = z.infer<typeof playerCombatProbeSchema>;

export function validPlayerCombatProbe(
  answer: PlayerCombatProbe,
  request: PlayerCombatProbeRequest,
): boolean {
  const { action, basis, requestId } = request.command;
  return action.kind === "choose" &&
    answer.viewerSeatId === request.viewerSeatId &&
    samePlayerBasis(answer.basis, basis) &&
    answer.requestId === requestId &&
    answer.decision === action.decision;
}
