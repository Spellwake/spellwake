// A bounded history of ignition points. Sample by distance so a fast
// sweep stays connected and a high polling rate cannot evict the trail.
export const trailCapacity = 128;
export const burnSeconds = 2.05;
export const burnRadius = (aspect: number, filmHeight: number) =>
  Math.min(0.139, aspect * 0.11, filmHeight * 0.196);

// Newest first. Each pulse has an origin, an animation start time and a strength
// derived from the interval between physical presses.
export const markPulseCount = 4;
export class MarkBursts {
  readonly samples = new Float32Array(markPulseCount * 4).fill(-1);
  pointerId: number | null = null;
  private lastPress = -Infinity;
  private growth = 0;

  clear() {
    this.pointerId = null;
    this.samples.fill(-1);
    this.lastPress = -Infinity;
    this.growth = 0;
  }

  press(event: PointerEvent, x: number, y: number, time: number) {
    // Input timestamps preserve the actual click speed even when rendering lags.
    const gap = event.timeStamp - this.lastPress;
    const pace = gap >= 700 ? 0 : 1 / (1 + (gap / 260) ** 2);
    this.growth = pace * (0.36 + 0.64 * this.growth);
    this.lastPress = event.timeStamp;
    this.pointerId = event.pointerId;
    this.emit(x, y, time, this.growth);
  }

  hold(x: number, y: number, time: number, size: number) {
    const elapsed = time - this.samples[2];
    const moved = Math.hypot(x - this.samples[0], y - this.samples[1]);
    if (elapsed >= 0.18 || (elapsed >= 0.055 && moved > size * 0.09)) {
      this.emit(x, y, time, 0);
    }
  }

  private emit(x: number, y: number, time: number, growth: number) {
    this.samples.copyWithin(4, 0);
    this.samples.set([x, y, time, growth]);
  }
}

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
