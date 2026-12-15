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

export function ribbonRanges(mark: HTMLImageElement) {
  // Only the alpha mask defines the paths. No filled logo is drawn in WebGL.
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
  const rows = 1024;
  const paths = new Float32Array(rows * 2 * 4);
  bands.forEach((band, side) => {
    for (let i = 0; i < rows; i++) {
      const t = (i / (rows - 1)) * (band.length - 1),
        a = Math.floor(t),
        b = Math.min(a + 1, band.length - 1);
      for (let axis = 0; axis < 3; axis++)
        paths[(side * rows + i) * 4 + axis] = band[a][axis] * (1 - (t - a)) + band[b][axis] * (t - a);
    }
  });
  return { rows, paths };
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

// Each moving line hands its position and velocity to exactly two triangles.
// Adjacent pairs share every corner at rest, including the slightly irregular
// interior cuts. Shuffling cell order avoids a visible scan across the screen.
export const columns = 200,
  rows = 150,
  count = columns * rows;
export const labelCount = 1600;
export function cutFilm() {
  const random = generator(4812);
  const cells = Array.from({ length: count }, (_, i) => i);
  for (let i = cells.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [cells[j], cells[i]] = [cells[i], cells[j]];
  }
  const points: [number, number][] = [];
  for (let y = 0; y <= rows; y++)
    for (let x = 0; x <= columns; x++) {
      const jitter = () => 0.48 * (random() - 0.5);
      points.push([
        (x + (x === 0 || x === columns ? 0 : jitter())) / columns - 0.5,
        (y + (y === 0 || y === rows ? 0 : jitter())) / rows - 0.5,
      ]);
    }
  const data = new Float32Array(count * 12);
  cells.forEach((cell, i) => {
    const a = cell + Math.floor(cell / columns),
      b = a + columns + 1;
    const corners = [points[a], points[a + 1], points[b + 1], points[b]];
    if (random() < 0.5) corners.push(corners.shift()!);
    data.set([random(), random(), random(), random(), ...corners.flat()], i * 12);
  });
  return data;
}

// Rasterize the live controls at their measured positions, so the escaping
// sparks can trace the type and borders before the HTML becomes interactive.
export function labelTargets() {
  const w = innerWidth,
    h = innerHeight;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  ctx.strokeStyle = ctx.fillStyle = "#fff";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  const random = generator(125);
  const points: number[][] = [];
  for (const el of document.querySelectorAll<HTMLElement>(
    ".brand,.tools .action,#menu,.controls button,#advance,.progress button",
  )) {
    const rect = el.getBoundingClientRect();
    if (!rect.width) continue;
    const { left: x, top: y, width, height } = rect;
    const style = getComputedStyle(el);
    const cx = x + width / 2,
      cy = y + height / 2;
    if (el.matches(".action")) ctx.strokeRect(x + 0.5, y + 0.5, width - 1, height - 1);
    if (el.matches("#menu,.progress button")) {
      const n = el.id === "menu" ? 4 : 0;
      for (const dy of [-n, n]) ctx.fillRect(x + 3, cy + dy, width - 6, 1.2);
    } else {
      ctx.font = style.fontWeight + " " + style.fontSize + " " + style.fontFamily;
      ctx.letterSpacing = style.letterSpacing;
      if (el.id === "pause" || el.id === "advance") {
        ctx.fillText(el.id === "pause" ? "Ⅱ" : "SCROLL  ↓", cx, cy + 1, width);
      } else {
        const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
        const range = document.createRange();
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
          const text = node.textContent?.trim();
          if (!text) continue;
          range.selectNodeContents(node);
          const bounds = range.getBoundingClientRect();
          ctx.fillText(text.toUpperCase(), bounds.left + bounds.width / 2, cy + 1, bounds.width);
        }
      }
    }
    const rw = Math.ceil(width),
      rh = Math.ceil(height),
      mask = ctx.getImageData(x, y, rw, rh).data;
    for (let i = 0; i < rw * rh; i++)
      if (mask[i * 4 + 3] > 64) points.push([(x + (i % rw) - w / 2) / h, (y + Math.floor(i / rw)) / h - 0.5]);
  }
  const result = new Float32Array(count * 2);
  for (let i = 0; i < labelCount; i++)
    result.set(points[Math.floor(random() * points.length)] ?? [0, 0], i * 2);
  return result;
}
