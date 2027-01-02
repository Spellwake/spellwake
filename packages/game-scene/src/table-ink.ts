// Shared drawing primitives from the Spellwake table-focus Flame / Light study.
// Coordinates are in study pixels. The caller owns scaling, clipping and lifetime.
type Point = [number, number];
const { sin, cos, PI: pi } = Math;

// Links live on canvases above the scene, so an inspected card cannot occlude
// them by depth. Hide the canvases themselves: a still link paints only once.
const linkCanvases = new Set<HTMLCanvasElement>();
const linkHiders = new Set<object>();
const showLinks = (canvas: HTMLCanvasElement) => {
  const visibility = linkHiders.size > 0 ? "hidden" : "";
  if (canvas.style.visibility !== visibility) canvas.style.visibility = visibility;
};

/** Hide every targeting link while `owner` presents a card in front of the table. */
export function setTargetLinksHidden(owner: object, hidden: boolean) {
  if (linkHiders.has(owner) === hidden) return;
  if (hidden) linkHiders.add(owner);
  else linkHiders.delete(owner);
  for (const canvas of linkCanvases) {
    if (canvas.isConnected) showLinks(canvas);
    else linkCanvases.delete(canvas);
  }
}

function trackLinkCanvas(canvas: HTMLCanvasElement | undefined) {
  if (!canvas || linkCanvases.has(canvas)) return;
  for (const old of linkCanvases) if (!old.isConnected) linkCanvases.delete(old);
  linkCanvases.add(canvas);
  showLinks(canvas);
}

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
  // Short links shrink their head so it never swallows the shaft.
  const headScale = (length: number) => Math.min(1, length / 70);

  // One solid point caps every link. The shaft ends in its notch, so nothing
  // runs across the face or spills past the tip onto the target's art.
  function arrowhead(neck: Point, tip: Point, size: number) {
    light(...tip, 20 * size, "#2f9cff8c");
    g.save();
    g.translate(...tip);
    g.rotate(Math.atan2(tip[1] - neck[1], tip[0] - neck[0]));
    g.scale(size, size);
    const head = new Path2D("M 0 0 L -33 -12 Q -27 -6 -24 0 Q -27 6 -33 12 Z");
    stroke(head, "#046ffc28", 12);
    stroke(head, "#148cff65", 5);
    g.globalCompositeOperation = "source-over";
    const face = g.createLinearGradient(0, 0, -32, 0);
    face.addColorStop(0, "#efffff");
    face.addColorStop(0.45, "#80e2ff");
    face.addColorStop(1, "#38a4f5");
    g.fillStyle = face;
    g.fill(head);
    g.fillStyle = "#1171d9a0";
    g.fill(new Path2D("M -1 0 L -33 12 Q -27 6 -24 0 Z"));
    stroke(head, "#c4f4ff", 1.4);
    g.restore();
  }

  function luminousLink(A: Point, D: Point, shaft: (width: number) => Path2D) {
    const [sx, sy] = A,
      [ex, ey] = D;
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
      stroke(shaft(w), c, w);
    light(sx, sy, 21, "#35a8ffb3");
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
    trackLinkCanvas(g.canvas);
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
    const length = Math.hypot(dx, dy),
      samples = 64,
      size = headScale(length);
    // Last point on the curve at least this far from the tip.
    const stop = (distance: number) => {
      let lo = 0,
        hi = 1;
      for (let j = 0; j < 20; j++) {
        const u = (lo + hi) / 2;
        if (Math.hypot(bez(u, 0) - ex, bez(u, 1) - ey) > distance) lo = u;
        else hi = u;
      }
      return lo;
    };
    const neck = stop(22 * size);
    // Each round cap ends at or before the tip, tapering the glow into the head.
    const end = (w: number) => (w > 44 * size ? stop(w / 2) : neck);
    if (lightOnly) {
      luminousLink(A, D, (w) => {
        const last = end(w);
        return thread(
          Array.from({ length: samples + 1 }, (_, j) => coords((last * j) / samples)),
        );
      });
      return arrowhead(coords(neck), D, size);
    }
    // Flames settle onto the shaft before it meets the target.
    const settle = (u: number) =>
      Math.min(1, Math.max(0, Math.hypot(bez(u, 0) - ex, bez(u, 1) - ey) - 22 * size) / 72);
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
    const shaft = (w: number) => curve(() => 0, 0, end(w));
    for (const [w, c] of [
      [58, "#001dee0d"],
      [42, "#001aec13"],
      [31, "#002fec20"],
      [22, "#0040ff38"],
      [14, "#0051ef48"],
      [8, "#136df472"],
    ] as const)
      stroke(shaft(w), c, w);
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
        const s = (lo + (hi - lo) * v) * neck,
          wavelet = wave(v);
        const tilt = 0.73 + 0.4 * sin(3 * t + seed);
        const rise =
          v * (tilt + wavelet * 1.8) +
          0.21 * sin(6 * v + seed + t * 2) * sin(pi * v);
        return coords(
          s,
          bend(s) + settle(s) * h * (rise + a * sin(pi * v) * (0.35 + wavelet * 0.55)),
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
        const s = (lo + (hi - lo) * v) * neck,
          d = h * 1.42 * settle(s);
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
            (0.7 + 0.34 * sin(21 * u - t * 9 + i)) *
            settle(u),
          0,
          neck,
        ),
        "#2ca1ff8f",
        1.1,
      );
    stroke(shaft(3.5), "#44adff", 3.5);
    stroke(shaft(1.8), "#d3fdff", 1.8);
    light(sx, sy, 23, "#12b5ff");
    arrowhead(coords(neck, bend(neck)), D, size);
  }

  // Centered on the cut edge: the card covers the inner half of every stroke,
  // leaving no strip of table between the two.
  function cardEdge(x: number, y: number) {
    const edge = new Path2D();
    edge.roundRect(x - 0.2, y - 0.2, 168.4, 234.4, 7.6);
    return edge;
  }

  // A crisp line on the cut edge with a short falloff. It stays inside the gap
  // between fanned cards, so a neighbour's light never washes over this one.
  function luminousRim(x: number, y: number) {
    const edge = cardEdge(x, y);
    g.save();
    // Leave the illustrated face untouched.
    const mask = new Path2D();
    mask.rect(x - 24, y - 24, 216, 282);
    mask.roundRect(x + 1.6, y + 1.6, 164.8, 230.8, 6.5);
    g.clip(mask, "evenodd");
    for (const [w, c] of [
      [12, "#0a63ff14"],
      [8, "#1680ff26"],
      [5, "#2c9bff4d"],
      [2.8, "#3fa9ffb0"],
      [1.1, "#a9e2ff"],
    ] as const)
      stroke(edge, c, w);
    g.restore();
  }

  function zoneRim(x: number, y: number, zone: "command" | "exile") {
    const edge = cardEdge(x, y);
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
  return { link, luminousRim, zoneRim };
}
