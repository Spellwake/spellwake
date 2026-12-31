import type { Anchors, AnchorRect } from "./anchors";

// Canonical QuantityControl size="xs" tabletop pill (82×28) + clearance envelope.
const halfWidth = 42;
const halfHeight = 15;
const gap = 6;
// Clear the lower-rim life badge sitting at top: 92% of the seat crest.
const seatLifeClearance = 10;
const minPillSpacingX = 2 * halfWidth + gap;

interface Point {
  x: number;
  y: number;
  /** True when anchored to the controller's top-bar seat chip because the card itself is off-screen. */
  seatFallback?: boolean | undefined;
}

export function placeDamageControls(
  targets: readonly string[],
  { rects, width, height }: Anchors,
  clearBottom: number,
  fallbackSeats?: ReadonlyMap<string, string>,
) {
  const side = rects.get("frame:hud-side");
  const ceiling = (rects.get("frame:hud-players")?.bottom ?? 0) + gap;
  const docked = side && side.width > width * 0.6 && side.top > height / 2;
  const floor = Math.min(height - clearBottom, docked ? side.top : height) - gap;
  const right = side && side.width < width * 0.6 ? side.left - gap : width - gap;
  const clampX = (raw: number) =>
    Math.max(gap + halfWidth, Math.min(raw, right - halfWidth));
  const visible = (rect: AnchorRect | undefined) =>
    rect &&
    rect.left + rect.width / 2 > 0 &&
    rect.left + rect.width / 2 < width &&
    rect.top + rect.height / 2 > 0 &&
    rect.top + rect.height / 2 < height;
  const boxes = targets.map((target) => {
    if (!target.startsWith("seat:")) return rects.get(target);
    // Follow the same public player bar endpoint as arrows when the camera
    // cannot see the player's crest. Reserve space for the life badge below the rim.
    const crest = rects.get("seat-crest:" + target.slice(5));
    if (crest && visible(crest)) {
      return { ...crest, bottom: crest.bottom + seatLifeClearance };
    }
    const bar = rects.get(target);
    return bar && { ...bar, bottom: Math.max(bar.bottom, ceiling) };
  });

  const placed = new Map<string, Point>();
  const withinBounds = ({ x, y }: Point) =>
    x >= gap + halfWidth &&
    x <= right - halfWidth &&
    y >= ceiling + halfHeight &&
    y <= floor - halfHeight;
  const hitsBox = (point: Point, ignoreBoxIndex = -1) =>
    boxes.some(
      (box, idx) =>
        idx !== ignoreBoxIndex &&
        box &&
        point.x + halfWidth > box.left &&
        point.x - halfWidth < box.right &&
        point.y + halfHeight > box.top &&
        point.y - halfHeight < box.bottom,
    );
  const collidesOtherPill = ({ x, y }: Point, ignoreTargets?: ReadonlySet<string>) =>
    Array.from(placed.entries()).some(
      ([key, other]) =>
        !ignoreTargets?.has(key) &&
        Math.abs(x - other.x) < minPillSpacingX &&
        Math.abs(y - other.y) < 2 * halfHeight + gap,
    );
  const free = (
    point: Point,
    ignoreBoxIndex = -1,
    ignoreTargets?: ReadonlySet<string>,
  ) =>
    withinBounds(point) &&
    !hitsBox(point, ignoreBoxIndex) &&
    !collidesOtherPill(point, ignoreTargets);

  // Pre-assign horizontal slots for visible card targets that share the same
  // row underneath their cards so adjacent blockers stay aligned underneath
  // rather than alternating above and below.
  const rowDesiredX = new Map<string, number>();
  const cardRows: { target: string; index: number; cx: number; belowY: number }[][] = [];
  targets.forEach((target, index) => {
    if (target.startsWith("seat:")) return;
    const box = boxes[index];
    if (!box || !visible(box)) return;
    const cx = box.left + box.width / 2;
    const belowY = box.bottom + halfHeight + gap;
    const row = cardRows.find(
      (entries) => Math.abs(entries[0]!.belowY - belowY) <= halfHeight,
    );
    const entry = { target, index, cx, belowY };
    if (row) row.push(entry);
    else cardRows.push([entry]);
  });
  for (const row of cardRows) {
    if (row.length < 2) continue;
    row.sort((a, b) => a.cx - b.cx);
    // Partition into tightly spaced horizontal clusters that would otherwise overlap.
    const clusters: (typeof row)[] = [];
    for (const item of row) {
      const last = clusters.at(-1);
      if (last && item.cx - last.at(-1)!.cx < minPillSpacingX) {
        last.push(item);
      } else {
        clusters.push([item]);
      }
    }
    for (const cluster of clusters) {
      if (cluster.length < 2) continue;
      const meanCx =
        cluster.reduce((sum, entry) => sum + entry.cx, 0) / cluster.length;
      const span = (cluster.length - 1) * minPillSpacingX;
      const startX = clampX(meanCx - span / 2);
      const maxStart = Math.max(gap + halfWidth, right - halfWidth - span);
      const baseX = Math.min(startX, maxStart);
      cluster.forEach((entry, offset) => {
        rowDesiredX.set(entry.target, clampX(baseX + offset * minPillSpacingX));
      });
    }
  }

  const unplaced: string[] = [];
  targets.forEach((target, i) => {
    const box = boxes[i];
    const isSeat = target.startsWith("seat:");
    if (box && visible(box)) {
      const cx = box.left + box.width / 2;
      const cy = box.top + box.height / 2;
      const x = clampX(rowDesiredX.get(target) ?? cx);
      const below = { x, y: box.bottom + halfHeight + gap };
      const above = { x: clampX(cx), y: box.top - halfHeight - gap };
      const onCard = {
        x: clampX(cx),
        y: Math.max(ceiling + halfHeight, Math.min(cy, floor - halfHeight)),
      };

      // 1) Always prefer directly underneath the target (below portrait+life or
      //    below the card). Fall back to above only when below does not fit.
      let point = [below, above].find((cand) => free(cand));

      // 2) If another box sits slightly below, try gentle horizontal nudges
      //    keeping the pill underneath first, then above.
      if (!point) {
        const shifts = [-36, 36, -72, 72];
        for (const dy of [below.y, above.y]) {
          for (const dx of shifts) {
            const cand = { x: clampX(cx + dx), y: dy };
            if (free(cand, i)) {
              point = cand;
              break;
            }
          }
          if (point) break;
        }
      }

      // 3) For a seat portrait, NEVER cover the player's portrait: if below/above
      //    collided with a nearby creature's box, still place cleanly below the
      //    life badge as long as it stays in bounds and clear of other pills.
      if (!point && isSeat) {
        if (withinBounds(below) && !collidesOtherPill(below)) {
          point = below;
        } else if (withinBounds(above) && !collidesOtherPill(above)) {
          point = above;
        }
      }

      // 4) Last resort for a visible non-seat card: centered on the card, clear of other pills.
      if (!point && !isSeat && free(onCard, i)) {
        point = onCard;
      }
      if (!point && !isSeat && withinBounds(onCard) && !collidesOtherPill(onCard)) {
        point = onCard;
      }
      if (point) {
        placed.set(target, point);
        return;
      }
    }

    // Off-screen creature on another seat (e.g. 6-player pod): anchor cleanly under
    // that opponent's top-bar seat chip instead of floating a box over the hand!
    const fallbackSeat = fallbackSeats?.get(target);
    const seatBar = fallbackSeat ? rects.get(fallbackSeat) : undefined;
    if (seatBar) {
      const seatCx = clampX(seatBar.left + seatBar.width / 2);
      for (let row = 0; row < 6; row++) {
        const cand: Point = {
          x: seatCx,
          y: Math.max(seatBar.bottom, ceiling) + halfHeight + 12 + row * (halfHeight * 2 + 18),
          seatFallback: true,
        };
        if (cand.y <= floor - halfHeight && !collidesOtherPill(cand)) {
          placed.set(target, cand);
          return;
        }
      }
    }

    unplaced.push(target);
  });

  // Fit only unmatched recipients beside the action dock. Never move a
  // visible target's control into the list because a different seat is away.
  const listWidth = Math.min(320, Math.max(0, right - gap));
  const heightFor = (count: number) =>
    Math.min(240, 72 * count + 18, Math.max(0, floor - ceiling));
  const listHeight = heightFor(unplaced.length);
  const list = {
    left: right - listWidth,
    top: floor - listHeight,
    width: listWidth,
    maxHeight: listHeight,
  };
  if (unplaced.length) {
    const obstacles = [...placed.values()].map(({ x, y }) => ({
      left: x - halfWidth,
      right: x + halfWidth,
      top: y - halfHeight,
      bottom: y + halfHeight,
    }));
    const bestSlot = (left: number) => {
      const blocked = [...obstacles, ...boxes]
        .filter((box) => box !== undefined)
        .filter((box) => box.right + gap > left && box.left < left + listWidth + gap)
        .sort((a, b) => b.bottom - a.bottom);
      let bottom = floor;
      let best = { top: floor, height: 0 };
      for (const box of [...blocked, { bottom: ceiling - gap, top: ceiling }]) {
        const avail = Math.min(listHeight, bottom - box.bottom - gap);
        if (avail > best.height) best = { top: bottom - avail, height: avail };
        if (avail >= listHeight) break;
        bottom = Math.min(bottom, box.top - gap);
      }
      return { left, ...best };
    };
    const near = bestSlot(list.left);
    const far = near.height < 72 ? bestSlot(gap) : near;
    const slot = far.height > near.height ? far : near;
    if (slot.height >= 72) {
      list.left = slot.left;
      list.top = slot.top;
      list.maxHeight = slot.height;
    } else {
      const byHeight = [...placed].sort((a, b) => b[1].y - a[1].y);
      for (const [target, point] of byHeight) {
        if (point.y + halfHeight + gap <= list.top) break;
        if (point.x + halfWidth + gap <= list.left) continue;
        placed.delete(target);
        unplaced.push(target);
        list.maxHeight = heightFor(unplaced.length);
        list.top = floor - list.maxHeight;
      }
    }
  }
  return { placed, unplaced, list };
}
