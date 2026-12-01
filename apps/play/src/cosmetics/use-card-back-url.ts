import type { CosmeticSleeve3DSpec } from "@spellwake/game-scene";
import { useAccountSummary } from "../data/account";
import { cardBackUrl, resolveSleeveFinish } from "./card-backs";
import { resolveSleeve3DSpec } from "./sleeve-catalog";

/** Read the current viewer's default for face-down cards. */
export function useCardBackUrl(): string {
  const account = useAccountSummary();
  return cardBackUrl(account.data?.defaults.backId);
}

/** Read whether the viewer's equipped sleeve is textured matte or smooth/glossy. */
export function useSleeveFinish(): "matte" | "smooth" {
  const account = useAccountSummary();
  return resolveSleeveFinish(account.data?.defaults.sleeveId);
}

/** Read the locked 3D spec for the viewer's equipped sleeve (or card back fallback). */
export function useEquippedSleeveSpec(): CosmeticSleeve3DSpec | null {
  const account = useAccountSummary();
  const sleeveId = account.data?.defaults.sleeveId;
  const backId = account.data?.defaults.backId;
  return resolveSleeve3DSpec(sleeveId) ?? resolveSleeve3DSpec(backId);
}
