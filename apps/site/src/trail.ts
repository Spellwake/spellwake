// A bounded history of ignition points. Sample by distance so a fast
// sweep stays connected and a high polling rate cannot evict the trail.
export const trailCapacity = 128;
export const burnSeconds = 2.05;
export const burnRadius = (aspect: number, filmHeight: number) =>
  Math.min(0.139, aspect * 0.11, filmHeight * 0.196);

export class BurnTrail {
  readonly samples = new Float32Array(trailCapacity * 3).fill(-10);
  private index = 0;
  private last = -10;
  private origin: { x: number; y: number } | null = null;
  private cursor: { x: number; y: number } | null = null;
  pointerId: number | null = null;

  clear() {
    this.release();
    this.samples.fill(-10);
    this.last = -10;
  }

  release() {
    this.pointerId = null;
    this.interrupt();
  }

  // Don't draw a connecting line across a control or the letterbox.
  interrupt() {
    this.origin = this.cursor = null;
  }

  private stamp(x: number, y: number, time: number) {
    this.samples.set([x, y, time], this.index * 3);
    this.index = (this.index + 1) % trailCapacity;
    this.last = time;
  }

  move(x: number, y: number, time: number, radius: number) {
    this.cursor = { x, y };
    const start = this.origin;
    if (!start) {
      this.stamp(x, y, time);
    } else {
      const dx = x - start.x,
        dy = y - start.y;
      const distance = Math.hypot(dx, dy);
      const spacing = radius * 0.42;
      if (distance < spacing && (time - this.last < 0.07 || distance < radius * 0.08)) return;
      const steps = Math.min(trailCapacity, Math.max(1, Math.round(distance / spacing)));
      const since = Math.max(this.last, time - 0.06);
      for (let i = 1; i <= steps; i++) {
        const t = i / steps;
        this.stamp(start.x + t * dx, start.y + t * dy, since + (time - since) * t);
      }
    }
    this.origin = this.cursor;
  }

  active(time: number) {
    // Keep the flame fed while the pointer rests, letting the old trail cool.
    if (this.cursor && time - this.last >= 0.49) {
      this.stamp(this.cursor.x, this.cursor.y, time);
      this.origin = this.cursor;
    }
    return time - this.last < burnSeconds;
  }
}
