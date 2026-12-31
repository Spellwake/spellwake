export type FanSlotPosition = "left" | "center" | "right";

export type FanSlot =
  | {
      position: FanSlotPosition;
      kind: "set";
      code: string;
      artIndex: 0 | 1 | 2;
      showSeal: boolean;
      muted: boolean;
    }
  | {
      position: FanSlotPosition;
      kind: "format";
      baseName: string | undefined;
      artIndex: 0 | 1 | 2;
      showSeal: boolean;
      muted: boolean;
    };

/**
 * Always produces a balanced 3-card fan ([left, center, right]) for a format:
 * - 3+ sets: the 3 most recently selected sets, each with its set seal.
 * - 2 sets: the 2 sets flanking the base format's showcase card in the center.
 * - 1 set: the selected set featured in the center, flanked by companion art from that set.
 * - 0 sets ("All sets"): the base format's showcase card in the center, flanked by companion era art.
 */
export function resolveFanSlots(rules: {
  sets: readonly string[];
  baseName?: string | undefined;
}): readonly [FanSlot, FanSlot, FanSlot] {
  if (rules.sets.length >= 3) {
    const [left, center, right] = rules.sets.slice(-3) as [
      string,
      string,
      string,
    ];
    return [
      { position: "left", kind: "set", code: left, artIndex: 0, showSeal: true, muted: false },
      { position: "center", kind: "set", code: center, artIndex: 0, showSeal: true, muted: false },
      { position: "right", kind: "set", code: right, artIndex: 0, showSeal: true, muted: false },
    ];
  }
  if (rules.sets.length === 2) {
    const [left, right] = rules.sets as [string, string];
    return [
      { position: "left", kind: "set", code: left, artIndex: 0, showSeal: true, muted: false },
      { position: "center", kind: "format", baseName: rules.baseName, artIndex: 0, showSeal: true, muted: false },
      { position: "right", kind: "set", code: right, artIndex: 0, showSeal: true, muted: false },
    ];
  }
  if (rules.sets.length === 1) {
    const [only] = rules.sets as [string];
    return [
      { position: "left", kind: "set", code: only, artIndex: 1, showSeal: false, muted: true },
      { position: "center", kind: "set", code: only, artIndex: 0, showSeal: true, muted: false },
      { position: "right", kind: "set", code: only, artIndex: 2, showSeal: false, muted: true },
    ];
  }
  return [
    { position: "left", kind: "format", baseName: rules.baseName, artIndex: 1, showSeal: false, muted: true },
    { position: "center", kind: "format", baseName: rules.baseName, artIndex: 0, showSeal: true, muted: false },
    { position: "right", kind: "format", baseName: rules.baseName, artIndex: 2, showSeal: false, muted: true },
  ];
}
