import type { Anchors, AnchorRect } from "./anchors";

// QuantityControl is 44 + 52 + 44 CSS pixels plus borders.
const halfWidth = 72;
const halfHeight = 24;
const gap = 8;

interface Point { x: number; y: number }

export function placeDamageControls(
  targets: readonly string[],
  { rects, width, height }: Anchors,
  clearBottom: number,
) {
  const side = rects.get("frame:hud-side");
  const ceiling = (rects.get("frame:hud-players")?.bottom ?? 0) + gap;
  const docked = side && side.width > width * 0.6 && side.top > height / 2;
  const floor = Math.min(height - clearBottom, docked ? side.top : height) - gap;
  const right = side && side.width < width * 0.6 ? side.left - gap : width - gap;
  const visible = (rect: AnchorRect | undefined) => rect &&
    rect.left + rect.width / 2 > 0 && rect.left + rect.width / 2 < width &&
    rect.top + rect.height / 2 > 0 && rect.top + rect.height / 2 < height;
  const boxes = targets.map(target => {
    if (!target.startsWith("seat:")) return rects.get(target);
    // Follow the same public player bar endpoint as arrows when the camera
    // cannot see the player's crest. Reserve space for life on the lower rim.
    const crest = rects.get("seat-crest:" + target.slice(5));
    if (crest && visible(crest)) return { ...crest, bottom: crest.bottom + 12 };
    const bar = rects.get(target);
    return bar && { ...bar, bottom: Math.max(bar.bottom, ceiling) };
  });
  const placed = new Map<string, Point>();
  const free = ({ x, y }: Point) =>
    x >= gap + halfWidth && x <= right - halfWidth &&
    y >= ceiling + halfHeight && y <= floor - halfHeight &&
    !boxes.some(box => box && x + halfWidth > box.left && x - halfWidth < box.right &&
      y + halfHeight > box.top && y - halfHeight < box.bottom) &&
    !Array.from(placed.values()).some(other =>
      Math.abs(x - other.x) < 2 * halfWidth + gap &&
      Math.abs(y - other.y) < 2 * halfHeight + gap);
  const unplaced: string[] = [];
  targets.forEach((target, i) => {
    const box = boxes[i];
    if (box && visible(box)) {
      const cx = box.left + box.width / 2;
      const x = Math.max(gap + halfWidth, Math.min(cx, right - halfWidth));
      const above = { x, y: box.top - halfHeight - gap };
      const below = { x, y: box.bottom + halfHeight + gap };
      // Keep the amount between the recipient and the middle of the field.
      // Prefer its opposite edge over moving it far away from its target.
      const point = Math.abs(x - cx) <= halfWidth &&
        (box.top + box.height / 2 < height / 2 ? [below, above] : [above, below]).find(free);
      if (point) {
        placed.set(target, point);
        return;
      }
    }
    unplaced.push(target);
  });

  // Fit only unmatched recipients beside the action dock. Never move a
  // visible target's control into the list because a different seat is away.
  const listWidth = Math.min(320, Math.max(0, right - gap));
  const heightFor = (count: number) => Math.min(240, 72 * count + 18, Math.max(0, floor - ceiling));
  const listHeight = heightFor(unplaced.length);
  const list = {
    left: right - listWidth, top: floor - listHeight,
    width: listWidth, maxHeight: listHeight,
  };
  if (unplaced.length) {
    const obstacles = [...placed.values()].map(({ x, y }) => ({
      left: x - halfWidth, right: x + halfWidth,
      top: y - halfHeight, bottom: y + halfHeight,
    }));
    // Prefer the space beside the action dock, then slide along its edge
    // until the scrollable list clears the other controls and their targets.
    const bestSlot = (left: number) => {
      const blocked = [...obstacles, ...boxes].filter(box => box !== undefined).filter(box =>
        box.right + gap > left && box.left < left + listWidth + gap,
      ).sort((a, b) => b.bottom - a.bottom);
      let bottom = floor;
      let best = { top: floor, height: 0 };
      for (const box of [...blocked, { bottom: ceiling - gap, top: ceiling }]) {
        const height = Math.min(listHeight, bottom - box.bottom - gap);
        if (height > best.height) best = { top: bottom - height, height };
        if (height >= listHeight) break;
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
      // A crowded board may have no free slot. Move only controls covered
      // by the list into it, including any caught when the list grows.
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
