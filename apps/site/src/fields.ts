// The same strand has two sets of coordinates. The first sits inside a silk
// ribbon of the mark. The second follows an edge in the opening video frame.
export function generator(state: number) {
  return () => {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0;
    return state / 4294967296;
  };
}
const clamp = (x: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, x));

function pixels(image: HTMLImageElement, w: number, h: number) {
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(image, 0, 0, w, h);
  return ctx.getImageData(0, 0, w, h);
}

function ribbonRanges(mark: HTMLImageElement) {
  // Use one raster of the approved vector for the strand paths, their colors
  // and the resolved mark. Coordinates are in units of the mark's height.
  const h = 1050,
    w = Math.round((h * mark.naturalWidth) / mark.naturalHeight);
  const raster = pixels(mark, w, h);
  type Span = [left: number, right: number, y: number];
  const bands: Span[][] = [[], []];
  for (let y = 0; y < h; y++) {
    const ranges: Span[] = [];
    let start = -1;
    for (let x = 0; x < w; x++) {
      if (raster.data[(y * w + x) * 4 + 3] > 125) {
        if (start === -1) start = x;
      } else if (start !== -1) {
        if (x - start > 2) ranges.push([(start - w / 2) / h, (x - w / 2) / h, (y + 0.5) / h - 0.5]);
        start = -1;
      }
    }
    if (ranges.length === 2) {
      bands[0].push(ranges[0]);
      bands[1].push(ranges[1]);
    } else if (ranges.length === 1) bands[y < h / 2 ? 1 : 0].push(ranges[0]);
  }
  if (!bands.every((r) => r.length > 150)) throw new Error("Could not sample the Spellwake mark");
  return { bands, raster };
}

export function contours(frame: HTMLImageElement, w = 900) {
  const h = Math.round((w * frame.naturalHeight) / frame.naturalWidth);
  const count = w * h,
    img = pixels(frame, w, h).data;
  const light = new Float32Array(count),
    dx = new Float32Array(count),
    dy = new Float32Array(count);
  const seeds: number[] = [];
  for (let i = 0; i < count; i++)
    light[i] = (img[4 * i] * 0.27 + img[4 * i + 1] * 0.64 + img[4 * i + 2] * 0.09) / 255;
  for (let y = 1; y < h - 1; y++) {
    for (let i = y * w + 1; i < (y + 1) * w - 1; i++) {
      const x =
        light[i - w + 1] +
        2 * light[i + 1] +
        light[i + w + 1] -
        light[i - w - 1] -
        2 * light[i - 1] -
        light[i + w - 1];
      const v =
        light[i + w - 1] +
        2 * light[i + w] +
        light[i + w + 1] -
        light[i - w - 1] -
        2 * light[i - w] -
        light[i - w + 1];
      const g = Math.sqrt(x * x + v * v) + 0.00001;
      dx[i] = -v / g;
      dy[i] = x / g;
      if (g > 0.17) seeds.push(i);
      if (g > 1.1) seeds.push(i);
    }
  }
  return { w, h, dx, dy, seeds, light };
}

export function makeStrands(mark: HTMLImageElement, frame: HTMLImageElement, compact: boolean) {
  const random = generator(4812),
    { bands, raster } = ribbonRanges(mark);
  const { w, h, dx, dy, seeds, light } = contours(frame);
  const count = compact ? 2800 : 5400,
    steps = compact ? 15 : 21;
  const vertices = new Float32Array(count * steps * 8);
  const indices = new Uint32Array(count * (steps + 1));
  if (!seeds.length) throw new Error("The opening image has no contours");
  let n = 0,
    k = 0;
  for (let i = 0; i < count; i++) {
    const side = i % 2,
      band = bands[side];
    const edge = random();
    const lane = edge < 0.16 ? (random() < 0.5 ? 0.004 : 0.996) : random();
    const long = random() < 0.085;
    const len = long ? 0.44 + random() * 0.5 : 0.025 + random() ** 2 * 0.34;
    const base = random() * (1 - len);
    const seed = random(),
      dir = random() < 0.5 ? 1 : -1;
    const index = seeds[Math.floor(random() * seeds.length)];
    let x = index % w,
      y = Math.floor(index / w),
      lastX = dx[index] * dir,
      lastY = dy[index] * dir;
    const speed = 0.52 + random() ** 2 * 2.8;
    for (let j = 0; j < steps; j++) {
      const t = j / (steps - 1);
      const u = (base + len * (side ? t : 1 - t)) * (band.length - 1);
      const a = Math.floor(u),
        b = Math.min(a + 1, band.length - 1);
      const f = clamp(lane + 0.026 * Math.sin(4 * t + seed * 21) * Math.sin(t * Math.PI), 0, 1);
      const stripe = (row: number) => band[row][0] * (1 - f) + band[row][1] * f;
      const ax = stripe(a) * (1 - u + a) + stripe(b) * (u - a);
      const ay = band[a][2] * (1 - u + a) + band[b][2] * (u - a);
      const cell = Math.round(y) * w + Math.round(x);
      indices[k++] = n / 8;
      vertices[n++] = ax;
      vertices[n++] = ay;
      vertices[n++] = x / w - 0.5;
      vertices[n++] = y / h - 0.5;
      vertices[n++] = seed;
      vertices[n++] = t;
      vertices[n++] = side;
      vertices[n++] = light[cell];
      // A tangent has two equivalent signs. Pick the one that keeps moving
      // forward, then damp changes of direction across text and corners.
      const sign = lastX * dx[cell] + lastY * dy[cell] < 0 ? -1 : 1;
      const vx = 0.69 * lastX + 0.31 * sign * dx[cell],
        vy = 0.69 * lastY + 0.31 * sign * dy[cell];
      const norm = Math.sqrt(vx * vx + vy * vy) || 1;
      lastX = vx / norm;
      lastY = vy / norm;
      x = clamp(x + speed * lastX, 1, w - 2);
      y = clamp(y + speed * lastY, 1, h - 2);
    }
    indices[k++] = 0xffffffff;
  }
  return { vertices, indices, raster };
}

type Point = [number, number];
// Cut the video plane into convex Voronoi cells. Every triangle of a shard
// shares its pivot, initial UVs and impulse so the surface closes on reverse.
export function shards(aspect: number, compact: boolean) {
  const rand = generator(836),
    points: Point[] = [],
    vertices: number[] = [];
  for (let i = 0; i < (compact ? 98 : 176); i++) {
    const r = Math.pow(rand(), 0.78) * 0.37,
      a = rand() * 6.283;
    points.push(i % 3 ? [rand(), rand()] : [0.5 + r * Math.cos(a), 0.5 + r * Math.sin(a)]);
  }
  for (const p of points) {
    let cell: Point[] = [
      [0, 0],
      [1, 0],
      [1, 1],
      [0, 1],
    ];
    for (const q of points) {
      if (p === q) continue;
      const x = (q[0] - p[0]) * aspect * aspect,
        y = q[1] - p[1];
      const dist = (a: Point) => x * (a[0] - (p[0] + q[0]) / 2) + y * (a[1] - (p[1] + q[1]) / 2);
      const next: Point[] = [];
      for (let i = 0; i < cell.length; i++) {
        const a = cell[i],
          b = cell[(i + 1) % cell.length],
          da = dist(a),
          db = dist(b);
        if (da <= 0) next.push(a);
        if (da <= 0 !== db <= 0) {
          const u = da / (da - db);
          next.push([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]);
        }
      }
      cell = next;
    }
    const seed = rand();
    cell.forEach((a, i) => {
      const b = cell[(i + 1) % cell.length];
      for (const v of [p, a, b]) vertices.push(...v, ...p, seed, v === p ? 1 : 0);
    });
  }
  return new Float32Array(vertices);
}
