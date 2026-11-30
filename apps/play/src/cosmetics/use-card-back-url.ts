import type { CosmeticSleeve3DSpec } from "@spellwake/game-scene";
import { useAccount } from "../auth/AccountProvider";
import { useAccountSummary } from "../data/account";
import { cardBackUrl, resolveSleeveFinish } from "./card-backs";
import { useDemoDefaults } from "./demo-cosmetics";
import { resolveSleeve3DSpec } from "./sleeve-catalog";

/** Read the current viewer's default for face-down cards. */
export function useCardBackUrl(): string {
  const { state } = useAccount();
  const account = useAccountSummary();
  const demo = useDemoDefaults();
  return cardBackUrl(
    state.status === "unconfigured" ? demo.back : account.data?.defaults.backId,
  );
}

/** Read whether the viewer's equipped sleeve is textured matte or smooth/glossy. */
export function useSleeveFinish(): "matte" | "smooth" {
  const { state } = useAccount();
  const account = useAccountSummary();
  const demo = useDemoDefaults();
  return resolveSleeveFinish(
    state.status === "unconfigured"
      ? demo.sleeve
      : account.data?.defaults.sleeveId,
  );
}

/** Read the locked 3D spec for the viewer's equipped sleeve (or card back fallback). */
export function useEquippedSleeveSpec(): CosmeticSleeve3DSpec | null {
  const { state } = useAccount();
  const account = useAccountSummary();
  const demo = useDemoDefaults();
  const sleeveId =
    state.status === "unconfigured"
      ? demo.sleeve
      : account.data?.defaults.sleeveId;
  const backId =
    state.status === "unconfigured" ? demo.back : account.data?.defaults.backId;
  return resolveSleeve3DSpec(sleeveId) ?? resolveSleeve3DSpec(backId);
}
