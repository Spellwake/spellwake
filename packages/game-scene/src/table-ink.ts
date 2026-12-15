// Shared drawing primitives from the Spellwake table-focus Flame / Light study.
// Coordinates are in study pixels. The caller owns scaling, clipping and lifetime.
type Point = [number, number];
const { sin, cos, PI: pi } = Math;
export function tableInk(g: CanvasRenderingContext2D) {
  function stroke(path: Path2D, ink: string | CanvasGradient, width: number) {
    g.lineWidth = width;
    g.strokeStyle = ink;
    g.stroke(path);
  }
  function light(x: number, y: number, r: number, tint: string) {
    const f = g.createRadialGradient(x, y, 0, x, y, r);
    f.addColorStop(0, tint);
    f.addColorStop(1, "#006cff00");
    g.fillStyle = f;
    g.fillRect(x - r, y - r, 2 * r, 2 * r);
  }
  function thread(points: Point[]) {
    const p = new Path2D();
    p.moveTo(...points[0]!);
    for (let j = 1; j < points.length; j++) p.lineTo(...points[j]!);
    return p;
  }
  function tongue(
    root: Point,
    tip: Point,
    mid: [Point, Point],
    inner: [Point, Point],
    ink: string,
  ) {
    const p = new Path2D();
    p.moveTo(...root);
    p.bezierCurveTo(...mid[0], ...mid[1], ...tip);
    p.bezierCurveTo(...inner[0], ...inner[1], ...root);
    g.fillStyle = ink;
    g.fill(p);
  }
  function luminousLink(A: Point, B: Point, C: Point, D: Point) {
    const [sx, sy] = A,
      [ex, ey] = D;
    const spine = new Path2D();
    spine.moveTo(sx, sy);
    spine.bezierCurveTo(...B, ...C, ex, ey);
    const hue = g.createLinearGradient(sx, sy, ex, ey);
    hue.addColorStop(0, "#389fff");
    hue.addColorStop(0.36, "#2282ff");
    hue.addColorStop(0.85, "#38baff");
    hue.addColorStop(1, "#bcf5ff");
    // A fine continuous core carries the relationship even with motion disabled.
    for (const [w, c] of [
      [42, "#004dff09"],
      [32, "#005bff12"],
      [22, "#005bff1a"],
      [16, "#006aff26"],
      [10, "#0085ff35"],
      [6, "#1287ff66"],
      [3.6, hue],
      [1.8, "#cfedff"],
    ] as const)
      stroke(spine, c, w);
    light(sx, sy, 21, "#35a8ffb3");
    light(ex, ey, 31, "#47afffbf");
    const angle = Math.atan2(ey - C[1], ex - C[0]);
    g.save();
    g.translate(ex, ey);
    g.rotate(angle);
    const head = new Path2D("M 0 0 L -33 -12 Q -28 -6 -23 0 Q -28 6 -33 12 Z");
    stroke(head, "#046ffc28", 14);
    stroke(head, "#148cff65", 6);
    g.globalCompositeOperation = "source-over";
    const face = g.createLinearGradient(0, 0, -32, 0);
    face.addColorStop(0, "#efffff");
    face.addColorStop(0.45, "#80e2ff");
    face.addColorStop(1, "#157fe3");
    g.fillStyle = face;
    g.fill(head);
    g.fillStyle = "#1171d9b8";
    g.fill(new Path2D("M -1 0 L -32 11 L -23 0 Z"));
    stroke(head, "#a5edff", 1.6);
    stroke(
      thread([
        [-23, 0],
        [-1, 0],
      ]),
      "#f5ffff",
      1.35,
    );
    g.restore();
  }
  function link(
    A: Point,
    B: Point,
    C: Point,
    D: Point,
    t: number,
    idx: number,
    lightOnly: boolean,
  ) {
    const [sx, sy] = A,
      [ex, ey] = D,
      dx = sx - ex,
      dy = sy - ey;
    const bez = (u: number, k: 0 | 1) =>
      A[k] * (1 - u) ** 3 +
      3 * B[k] * u * (1 - u) ** 2 +
      3 * C[k] * u * u * (1 - u) +
      D[k] * u * u * u;
    const coords = (u: number, d = 0): Point => {
      const x = bez(u, 0),
        y = bez(u, 1);
      if (!d) return [x, y];
      const vx = bez(u + 0.002, 0) - x,
        vy = bez(u + 0.002, 1) - y,
        s = d / Math.max(0.00001, Math.hypot(vx, vy));
      return [x - vy * s, y + vx * s];
    };
    if (lightOnly) return luminousLink(A, B, C, D);
    const length = Math.hypot(dx, dy),
      samples = 64;
    const bend = (u: number) =>
      sin(pi * u) *
      (sin(10 * u - t * 5) +
        1.8 * sin(16 * u - t * 8) +
        0.65 * sin(38 * u - t * 13));
    const curve = (f: (u: number) => number, lo = 0, hi = 1, n = samples) =>
      thread(
        Array.from({ length: n + 1 }, (_, j) => {
          const u = lo + ((hi - lo) * j) / n;
          return coords(u, bend(u) + f(u));
        }),
      );
    const spine = curve(() => 0);
    for (const [w, c] of [
      [58, "#001dee0d"],
      [42, "#001aec13"],
      [31, "#002fec20"],
      [22, "#0040ff38"],
      [14, "#0051ef48"],
      [8, "#136df472"],
    ] as const)
      stroke(spine, c, w);
    const noise = (k: number) =>
      0.5 + 0.5 * sin(87.223 * k + 11.17 * cos(9 * k));
    const n = Math.min(100, Math.max(20, Math.round(length / 9)));
    for (let j = 0; j < n; j++) {
      // Stream in the direction of the target. Each tongue grows and exhausts
      // at the same pace as its own edge ripples.
      const seed = j + idx * 31,
        phase =
          (j / n + t * (0.26 + 0.12 * noise(seed)) + 0.18 * noise(seed + 10)) %
          1;
      const l = Math.min(0.46, (48 + 112 * noise(seed + 8)) / length);
      const u = phase * (1 + l) - l,
        lo = Math.max(u, 0),
        hi = Math.min(1, u + l);
      const sign = j % 3 === 0 ? -1 : 1,
        strength = Math.sin(pi * phase) ** 0.62;
      const h =
        sign *
        strength *
        (6 + noise(seed + 50) * 24) *
        (0.91 + 0.15 * sin(4 * t + seed));
      const wave = (v: number) =>
        0.2 * sin(v * 6.4 + seed + t * 1.3) +
        0.1 * sin(v * 13 + seed + t * 2.1) +
        0.05 * sin(22 * v - t * 2 + seed);
      const q = (v: number, a = 0) => {
        const s = lo + (hi - lo) * v,
          wavelet = wave(v);
        const tilt = 0.73 + 0.4 * sin(3 * t + seed);
        const rise =
          v * (tilt + wavelet * 1.8) +
          0.21 * sin(6 * v + seed + t * 2) * sin(pi * v);
        return coords(
          s,
          bend(s) + h * (rise + a * sin(pi * v) * (0.35 + wavelet * 0.55)),
        );
      };
      const p = new Path2D();
      p.moveTo(...q(0));
      for (let m = 1; m <= 18; m++) p.lineTo(...q(m / 18, 1));
      for (let m = 17; m >= 0; m--) p.lineTo(...q(m / 18, -0.49));
      const [x, y] = q(0),
        [xx, yy] = q(1);
      const ink = g.createLinearGradient(x, y, xx, yy);
      ink.addColorStop(0, "#244eff00");
      ink.addColorStop(0.47, j % 3 === 0 ? "#0076ff61" : "#0a6bff83");
      ink.addColorStop(1, "#084aff10");
      g.fillStyle = ink;
      g.fill(p);
      if (j % 3 !== 0)
        stroke(
          thread(Array.from({ length: 18 }, (_, m) => q(m / 18, 0.55))),
          "#288eff62",
          0.6 + noise(seed),
        );
      if (j % 3 === 1) {
        light(xx, yy, 8, "#0d62ff61");
        stroke(thread([q(0.977), q(1)]), "#65e1ffb5", 1.5);
      }
      if (j % 4 === 0) {
        const v = 0.7 + noise(seed + 15) * 0.24;
        const s = lo + (hi - lo) * v,
          d = h * 1.42;
        stroke(
          thread([coords(s, d), coords(s + 0.009, d * 1.04)]),
          "#2b91ffed",
          1.4,
        );
      }
    }
    for (let i = 0; i < 4; i++)
      stroke(
        curve(
          (u) =>
            sin(pi * u) *
            (3.5 + i * 1.4) *
            sin(14 * u - 6 * t + 3.8 * i) *
            (0.7 + 0.34 * sin(21 * u - t * 9 + i)),
        ),
        "#2ca1ff8f",
        1.1,
      );
    stroke(spine, "#44adff", 3.5);
    stroke(spine, "#d3fdff", 1.8);
    const [px, py] = coords(0.975),
      theta = Math.atan2(ey - py, ex - px);
    light(sx, sy, 23, "#12b5ff");
    light(ex, ey, 27, "#0371feac");
    g.save();
    g.translate(ex, ey);
    g.rotate(theta);
    const head = new Path2D(
      "M 0 0 Q -12 -1 -35 -13 L -23 0 L -35 13 Q -12 1 0 0 Z",
    );
    stroke(head, "#0053ff5a", 9);
    stroke(head, "#278eff", 3);
    g.fillStyle = "#c1fbff";
    g.fill(head);
    g.restore();
  }

  function rim(x: number, y: number, t: number) {
    const p = new Path2D();
    p.roundRect(x - 1, y - 1, 170, 236, 11);
    g.save();
    for (const [w, c] of [
      [26, "#0029db1b"],
      [14, "#003fff36"],
      [7, "#0062ed70"],
      [3.8, "#199fff9c"],
      [1.5, "#c0faff"],
    ] as const)
      stroke(p, c, w);
    for (const [X, Y, dX, dY, n] of [
      [x + 8, y - 2, 1, 0, 152],
      [x + 170, y + 10, 0, 1, 214],
      [x + 160, y + 236, -1, 0, 152],
      [x - 2, y + 224, 0, -1, 214],
    ] as const) {
      const q = (s: number, h: number): Point => [
        X + s * dX + h * dY,
        Y + s * dY - h * dX,
      ];
      // One seamless two-second loop. Fade out before rounding each corner.
      const count = dX === 0 ? 6 : 4,
        step = (n + 40) / count;
      for (let j = 0; j < count; j++) {
        const k = ((j * step + X + Y + t * 2 * step) % (n + 40)) - 38;
        const l = 20 + 13 * sin(Y + (4 * pi * k) / (n + 40));
        const h = 7 + 6 * sin(X + t * 2 * pi + (6 * pi * k) / (n + 40));
        if (k < 0 || k + l > n) continue;
        g.save();
        g.globalAlpha *= Math.min(1, k / 10, (n - k - l) / 10);
        tongue(
          q(k, 0),
          q(k + l, h * 0.6),
          [q(k + l * 0.4, h), q(k + l * 0.55, 0)],
          [q(k + l * 0.5, -1), q(k + l * 0.38, h * 0.3)],
          "#168cff94",
        );
        light(...q(k, 2), 13, "#0074ff6d");
        g.restore();
      }
    }
    g.restore();
  }
  // Static Light uses the same attachment points, without time, particles or pulses.
  function luminousRim(x: number, y: number) {
    const edge = new Path2D();
    edge.roundRect(x - 1, y - 1, 170, 236, 11);
    g.save();

    // The broad strokes spill outward. Leave the illustrated face untouched.
    const mask = new Path2D();
    mask.rect(x - 24, y - 24, 216, 282);
    mask.roundRect(x + 1.2, y + 1.2, 165.6, 231.6, 9);
    g.clip(mask, "evenodd");
    for (const [w, c] of [
      [38, "#0751ff0b"],
      [29, "#075aff10"],
      [21, "#057bff1c"],
      [14, "#137dff28"],
      [8, "#008fff4b"],
      [4.8, "#1796ff83"],
      [2.65, "#37b2ffc2"],
      [1.3, "#a7edff"],
    ] as const)
      stroke(edge, c, w);
    const sheen = g.createLinearGradient(x - 4, y + 5, x + 171, y + 230);
    sheen.addColorStop(0, "#b1ffff8c");
    sheen.addColorStop(0.28, "#3592ff18");
    sheen.addColorStop(0.7, "#50bbff00");
    sheen.addColorStop(1, "#acfaff86");
    stroke(edge, sheen, 2.4);
    g.globalAlpha *= 0.68;
    light(x + 7, y + 2, 34, "#278affae");
    light(x + 159, y + 232, 34, "#268cffac");
    g.restore();
  }

  function zoneRim(x: number, y: number, zone: "command" | "exile") {
    const edge = new Path2D();
    edge.roundRect(x - 1.2, y - 1.2, 170.4, 236.4, 8.5);
    const gold = zone === "command";
    // Continuous amber/violet falloff, with a finer, quieter core than a play.
    g.save();
    const intensity = g.globalAlpha;
    for (let width = 36; width >= 2; width -= 1) {
      g.globalAlpha = intensity * 0.095 * Math.exp(-width / 7);
      stroke(edge, gold ? "#ffa820" : "#ac68ff", width);
    }
    g.restore();
    stroke(edge, gold ? "#ffdb94ab" : "#e2c0ffab", 1.7);
  }
  return { link, rim, luminousRim, zoneRim };
}
