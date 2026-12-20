import type { PlayerObject } from "@spellwake/application-contracts";
import { scryfallImage } from "../data/scryfall-images";

/** Canonical Scryfall reminder-token printings (matching `token-prints.json`) for face-down permanents. */
const FACE_DOWN_SCRYFALL_IDS: Readonly<Record<string, string>> = {
  manifest: "01104ab1-84e1-4c78-853d-637c6554bdf9",
  morph: "5430da88-b72e-4d64-bd3c-b21062cac1c2",
  disguise: "241b3b6d-a25f-4a43-b5d6-1d1079e7e498",
};

const FACE_DOWN_LABELS: Readonly<Record<string, string>> = {
  manifest: "Manifest",
  cloak: "Cloak",
  forest: "Forest",
  morph: "Morph",
  disguise: "Disguise",
} satisfies Record<NonNullable<PlayerObject["faceDown"]>, string>;

export function hasFaceDownReminder(faceDown: string): boolean {
  return Object.hasOwn(FACE_DOWN_SCRYFALL_IDS, faceDown);
}

export function faceDownScryfallUrl(
  faceDown: string | null | undefined,
): string | undefined {
  if (!faceDown) return undefined;
  const id = FACE_DOWN_SCRYFALL_IDS[faceDown];
  return id ? scryfallImage(id, "normal") ?? undefined : undefined;
}

export function faceDownLabel(faceDown: string | null | undefined): string {
  if (!faceDown) return "Face-down card";
  return FACE_DOWN_LABELS[faceDown] ?? "Face-down card";
}
