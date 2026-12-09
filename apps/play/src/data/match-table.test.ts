import { describe, expect, test } from "bun:test";
import { playerSnapshotSchema } from "@spellwake/application-contracts";
import { PREVIEW_SEATS, previewSnapshot } from "../match/preview-table";
import { collectPlayerCounters } from "../match/seat-counters";
import {
  layoutTable,
  overviewCells,
  rowCentres,
  seatBoard,
} from "../match/table-model";

const snapshot = previewSnapshot();
const stage = { width: 1440, height: 900 };
const you = PREVIEW_SEATS[0].seatId;
const alex = PREVIEW_SEATS[1].seatId;

describe("the preview table", () => {
  test("is a snapshot the player-view contract accepts", () => {
    expect(playerSnapshotSchema.safeParse(snapshot).success).toBe(true);
  });

  test("each seat's board is read from the shared battlefield", () => {
    const board = seatBoard(snapshot, you);
    expect(board.front.map((card) => card.identity.kind)).toEqual([
      "known",
      "known",
      "known",
    ]);
    expect(board.lands).toHaveLength(4);
    expect(board.others).toHaveLength(1);
    expect(board.graveyard).toHaveLength(1);
    expect(board.hand).toHaveLength(10);
    // Another seat's hand is counted, never shown.
    const other = seatBoard(snapshot, alex);
    expect(other.hand).toHaveLength(0);
    expect(other.handCount).toBe(5);
  });
});

describe("laying out the table", () => {
  test("a row is centred, and squeezes rather than leaving its room", () => {
    expect(rowCentres([100, 100], 500, 1000, 20)).toEqual([440, 560]);
    const squeezed = rowCentres(
      Array.from({ length: 12 }, () => 100),
      500,
      600,
      10,
    );
    expect(squeezed[0]! - 50).toBeGreaterThanOrEqual(199.9);
    expect(squeezed.at(-1)! + 50).toBeLessThanOrEqual(800.1);
    expect(squeezed).toEqual([...squeezed].sort((a, b) => a - b));
  });

  test("your view shows all seats on uniform 24x14 playmats plus your hand", () => {
    const layout = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    expect(layout.tilted).toBe(true);
    expect(layout.playmats).toHaveLength(6);
    const firstMat = layout.playmats[0]!;
    for (const mat of layout.playmats) {
      expect(mat.width).toBeCloseTo(firstMat.width, 4);
      expect(mat.height).toBeCloseTo(firstMat.height, 4);
      expect(mat.width / mat.height).toBeCloseTo(24 / 14, 4);
    }
    const hand = layout.placements.filter((p) => p.zone === "hand");
    expect(hand).toHaveLength(10);
    expect(hand.every((p) => p.kind === "card")).toBe(true);
    // Viewer's lands lie nearer the player than creatures do.
    const y = (kind: string) =>
      layout.placements.find(
        (p) =>
          p.seatId === you &&
          p.object?.publicProperties?.cardTypes.includes(kind as never),
      )!.y;
    expect(y("land")).toBeGreaterThan(y("creature"));
  });

  test("viewing an opponent's seat shows their hand (known faces + hidden backs) and tapped cards", () => {
    const layout = layoutTable(snapshot, { kind: "seat", seatId: alex }, stage);
    const hand = layout.placements.filter((p) => p.zone === "hand");
    expect(hand).toHaveLength(5);
    expect(hand.every((p) => p.kind === "back" && p.object === null)).toBe(
      true,
    );
    // Alex's tapped lands lie on their side.
    expect(
      layout.placements.filter(
        (p) => p.seatId === alex && p.rotate === 90 && p.zone !== "hand",
      ),
    ).toHaveLength(2);
  });

  test("the whole table keeps every seat's exact physical playmat, cards, and your hand", () => {
    const home = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    const whole = layoutTable(snapshot, { kind: "overview" }, stage);
    expect(whole.tilted).toBe(false);
    expect(whole.focusedSeatId).toBeNull();
    expect(whole.labels).toHaveLength(6);
    // Viewer hand stays right in place during overview.
    expect(whole.placements.filter((p) => p.zone === "hand")).toHaveLength(10);
    expect(overviewCells(6).filter((cell) => cell.row === "top")).toHaveLength(
      3,
    );
    // Zero playmat shrinking or teleporting between seated and overview views.
    expect(whole.playmats).toEqual(home.playmats);
    // Zero card teleporting between seated and overview views (table cards keep identical coords).
    const homeTable = home.placements.filter((p) => p.zone !== "hand");
    const wholeTable = whole.placements.filter((p) => p.zone !== "hand");
    expect(wholeTable.map((p) => [p.key, p.x, p.y, p.width])).toEqual(
      homeTable.map((p) => [p.key, p.x, p.y, p.width]),
    );
  });

  test("focusing another seat pans camera without shifting any playmat or card", () => {
    const home = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    const opp = layoutTable(snapshot, { kind: "seat", seatId: alex }, stage);
    expect(opp.focusedSeatId).toBe(alex);
    expect(opp.playmats).toEqual(home.playmats);
    const homeTable = home.placements.filter((p) => p.zone !== "hand");
    const oppTable = opp.placements.filter((p) => p.zone !== "hand");
    expect(oppTable.map((p) => [p.key, p.x, p.y, p.width])).toEqual(
      homeTable.map((p) => [p.key, p.x, p.y, p.width]),
    );
  });

  test("a card keeps one identity across views, so it travels", () => {
    const home = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    const whole = layoutTable(snapshot, { kind: "overview" }, stage);
    const keys = new Set(whole.placements.map((p) => p.key));
    for (const p of home.placements.filter((p) => p.zone !== "hand"))
      expect(keys.has(p.key)).toBe(true);
  });

  test("docked controls push the board up, not off the stage", () => {
    const phone = { width: 390, height: 844 };
    const free = layoutTable(snapshot, { kind: "seat", seatId: you }, phone);
    const docked = layoutTable(
      snapshot,
      { kind: "seat", seatId: you },
      phone,
      230,
    );
    const lowest = (layout: typeof free) =>
      Math.max(
        ...layout.placements.filter((p) => p.zone !== "hand").map((p) => p.y),
      );
    expect(lowest(docked)).toBeLessThan(lowest(free));
    expect(lowest(docked)).toBeLessThan(phone.height - 230);
  });
});

describe("on-board player seat counters", () => {
  test("merges poison and custom player counters without duplicates and skips zeros", () => {
    expect(
      collectPlayerCounters({ poison: "0", counters: [] }),
    ).toEqual([]);
    expect(
      collectPlayerCounters({
        poison: "3",
        counters: [
          { name: "energy", count: "4" },
          { name: "experience", count: "0" },
          { name: "rad", count: "2" },
        ],
      }),
    ).toEqual([
      { key: "poison", label: "Poison", count: "3", tone: "poison" },
      { key: "energy", label: "Energy", count: "4", tone: "energy" },
      { key: "rad", label: "Rad", count: "2", tone: "rad" },
    ]);
    expect(
      collectPlayerCounters({
        poison: "2",
        counters: [{ name: "poison", count: "2" }],
      }),
    ).toEqual([{ key: "poison", label: "Poison", count: "2", tone: "poison" }]);
  });
});
