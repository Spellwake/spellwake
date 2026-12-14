import { describe, expect, it } from "bun:test";
import {
  pickSpatialCandidate,
  type RectLike,
  type SpatialCandidate,
} from "./spatial-navigation";
import {
  stepTabletopZoneFocus,
  type TabletopZoneBand,
} from "../match/tabletop-focus";

function rect(left: number, top: number, width: number, height: number): RectLike {
  return { left, top, right: left + width, bottom: top + height, width, height };
}

describe("2D spatial navigation (pickSpatialCandidate)", () => {
  const grid: readonly SpatialCandidate[] = [
    { id: "r0c0", rect: rect(0, 0, 100, 40) },
    { id: "r0c1", rect: rect(120, 0, 100, 40) },
    { id: "r0c2", rect: rect(240, 0, 100, 40) },
    { id: "r1c0", rect: rect(0, 80, 100, 40) },
    { id: "r1c1", rect: rect(120, 80, 100, 40) },
    { id: "r1c2", rect: rect(240, 80, 100, 40) },
  ];

  it("prefers column-aligned targets on up/down and row-aligned targets on left/right", () => {
    const cur = grid[1]!; // r0c1
    const others = grid.filter((c) => c.id !== cur.id);
    expect(pickSpatialCandidate(cur.rect, others, "down")?.id).toBe("r1c1");
    expect(pickSpatialCandidate(cur.rect, others, "left")?.id).toBe("r0c0");
    expect(pickSpatialCandidate(cur.rect, others, "right")?.id).toBe("r0c2");
    expect(pickSpatialCandidate(cur.rect, others, "up")).toBeNull();
  });

  it("hops across uneven layouts by favoring cross-axis overlap over diagonal distance", () => {
    const origin = rect(200, 0, 120, 40);
    const candidates: readonly SpatialCandidate[] = [
      // Closer diagonally (top=50) but off to the left
      { id: "off-left", rect: rect(20, 50, 80, 40) },
      // Directly below (top=90) with full X overlap
      { id: "aligned-below", rect: rect(210, 90, 100, 40) },
    ];
    expect(pickSpatialCandidate(origin, candidates, "down")?.id).toBe(
      "aligned-below",
    );
  });
});

describe("tabletop zone focus (stepTabletopZoneFocus)", () => {
  const zones: readonly TabletopZoneBand[] = [
    {
      zone: "hand",
      items: [
        { id: "h0", centerX: 200, centerY: 820 },
        { id: "h1", centerX: 350, centerY: 820 },
        { id: "h2", centerX: 500, centerY: 820 },
      ],
    },
    {
      zone: "your_lands",
      items: [
        { id: "l0", centerX: 220, centerY: 640 },
        { id: "l1", centerX: 480, centerY: 640 },
      ],
    },
    {
      zone: "your_creatures",
      items: [
        { id: "c0", centerX: 240, centerY: 500 },
        { id: "c1", centerX: 510, centerY: 500 },
      ],
    },
    {
      zone: "stack",
      items: [], // empty zone should be skipped cleanly
    },
    {
      zone: "opponent_board",
      items: [
        { id: "o0", centerX: 300, centerY: 260 },
        { id: "o1", centerX: 540, centerY: 260 },
      ],
    },
  ];

  it("enters on priority card if present, otherwise middle card of hand", () => {
    expect(stepTabletopZoneFocus(zones, null, "right")?.id).toBe("h1");

    const withPlayable: TabletopZoneBand[] = [
      {
        zone: "hand",
        items: [
          { id: "h0", centerX: 200, centerY: 820 },
          { id: "h1", centerX: 350, centerY: 820 },
          { id: "h2", centerX: 500, centerY: 820, priority: true },
        ],
      },
      ...zones.slice(1),
    ];
    expect(stepTabletopZoneFocus(withPlayable, null, "up")?.id).toBe("h2");
  });

  it("steps horizontally inside a zone (clamped at ends) and vertically across zones preserving X", () => {
    expect(stepTabletopZoneFocus(zones, "h1", "right")?.id).toBe("h2");
    expect(stepTabletopZoneFocus(zones, "h2", "right")?.id).toBe("h2"); // clamped
    expect(stepTabletopZoneFocus(zones, "h0", "left")?.id).toBe("h0"); // clamped

    // Up from h2 (x=500) -> your_lands l1 (x=480) -> your_creatures c1 (x=510) -> skips empty stack -> opponent_board o1 (x=540)
    expect(stepTabletopZoneFocus(zones, "h2", "up")?.id).toBe("l1");
    expect(stepTabletopZoneFocus(zones, "l1", "up")?.id).toBe("c1");
    expect(stepTabletopZoneFocus(zones, "c1", "up")?.id).toBe("o1");
    // Down from o0 (x=300) -> skips empty stack -> c0 (x=240)
    expect(stepTabletopZoneFocus(zones, "o0", "down")?.id).toBe("c0");
  });
});
