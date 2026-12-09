import type {
  CardBack3DStyle,
  CosmeticSleeve3DSpec,
} from "@spellwake/game-scene";
import { useAccountSummary } from "../data/account";
import {
  MAGIC_CARD_BACK_ID,
  cardBackUrl,
  resolveSleeveFinish,
} from "./card-backs";
import { resolveSleeve3DSpec } from "./sleeve-catalog";

/** Resolve any card-back cosmetic ID to its 3D `CardBack3DStyle`. */
export function resolveCardBack3DStyle(
  backId: string | null | undefined,
): CardBack3DStyle {
  if (!backId) return "spellwake-midnight-default";
  if (backId === MAGIC_CARD_BACK_ID) return "classic-magic";
  return (
    resolveSleeve3DSpec(backId)?.defaultBackStyle ??
    "spellwake-midnight-default"
  );
}

/** Read the current viewer's default 3D card-back style (for clear sleeves & toploaders). */
export function useEquippedCardBackStyle(): CardBack3DStyle {
  const account = useAccountSummary();
  return resolveCardBack3DStyle(account.data?.defaults.backId);
}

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

/** Read the locked 3D spec for the viewer's equipped sleeve (or Obsidian Charcoal Matte fallback). */
export function useEquippedSleeveSpec(): CosmeticSleeve3DSpec | null {
  const account = useAccountSummary();
  const sleeveId = account.data?.defaults.sleeveId;
  return (
    resolveSleeve3DSpec(sleeveId) ??
    resolveSleeve3DSpec("default-sleeve-charcoal-matte")
  );
}
