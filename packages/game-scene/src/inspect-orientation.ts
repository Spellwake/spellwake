import { SLEEVE_HEIGHT, SLEEVE_WIDTH } from "spellwake-renderer-benchmark/card-geometry";

export type InspectFace = {
  /** The host lays this card out sideways (planes and phenomena). */
  landscape?: boolean | undefined;
  fallback?: { typeLine?: string | undefined } | undefined;
};

/** Battles are printed sideways. Only the front of a combined type line counts. */
export function isBattleFace(typeLine: string | undefined): boolean {
  const front = typeLine?.split("//")[0] ?? "";
  return /\bbattle\b/i.test(front.split(/[—–-]/)[0]!);
}

/** Clockwise turn that makes the inspected face upright. A Battle's reverse is
 * a portrait card, so it turns back upright as it flips. */
export function inspectTurnDeg(
  card: InspectFace,
  faceDown: boolean,
  flipProgress: number,
): number {
  if (!faceDown && isBattleFace(card.fallback?.typeLine)) {
    const flip = Math.max(0, Math.min(1, flipProgress));
    return 90 * (1 - flip * flip * (3 - 2 * flip));
  }
  return card.landscape ? 90 : 0;
}

/** Fit a Battle into a frame its host measured for a portrait card: inside the
 * stage, and short of the details column when the card is shifted beside one. */
export function inspectWidthPx(
  card: InspectFace,
  faceDown: boolean,
  frame: { targetWidthPx: number; shiftLeftPx: number },
  stageWidth: number,
): number {
  if (card.landscape || faceDown || !isBattleFace(card.fallback?.typeLine)) {
    return frame.targetWidthPx;
  }
  const shift = Math.abs(frame.shiftLeftPx);
  const room = Math.min(
    stageWidth - 2 * shift - 32,
    shift > 0 ? frame.targetWidthPx * 1.12 + 24 : Infinity,
  );
  return Math.min(frame.targetWidthPx, Math.max(1, room) * (SLEEVE_WIDTH / SLEEVE_HEIGHT));
}
