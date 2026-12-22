export function generator(state: number) {
  return () => {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0;
    return state / 4294967296;
  };
}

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

export type ContourData = {
  w: number;
  h: number;
  dx: Float32Array;
  dy: Float32Array;
  seeds: Int32Array;
  light: Float32Array;
};

const contourCache = new WeakMap<HTMLImageElement, ContourData>();

export function contours(frame: HTMLImageElement, w = 900): ContourData {
  const h = Math.round((w * frame.naturalHeight) / frame.naturalWidth);
  const count = w * h,
    img = pixels(frame, w, h).data;
  const light = new Float32Array(count),
    dx = new Float32Array(count),
    dy = new Float32Array(count);
  const rawSeeds = new Int32Array(count * 2);
  let seedCount = 0;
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
      if (g > 0.17) rawSeeds[seedCount++] = i;
      if (g > 1.1) rawSeeds[seedCount++] = i;
    }
  }
  return { w, h, dx, dy, seeds: rawSeeds.subarray(0, seedCount), light };
}

export function cachedContours(frame: HTMLImageElement, w = 640): ContourData {
  let cached = contourCache.get(frame);
  if (!cached || cached.w !== w) {
    cached = contours(frame, w);
    contourCache.set(frame, cached);
  }
  return cached;
}

// Keep even coverage for the interactive burn, independent of the opening.
const columns = 300,
  rows = 200;
export const count = (columns * rows) / 2;
export const labelCount = 1600;
export function particleSeeds() {
  const random = generator(4812);
  const samples = Array.from({ length: count * 2 }, (_, i) => i);
  for (let i = samples.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [samples[j], samples[i]] = [samples[i], samples[j]];
  }
  const data = new Float32Array(count * 8);
  for (let i = 0; i < count; i++) {
    const base = i * 8;
    for (let j = 0; j < 4; j++) data[base + j] = random();
    for (let j = 0; j < 2; j++) {
      const cell = samples[2 * i + j];
      data[base + 4 + 2 * j] = ((cell % columns) + 0.08 + 0.84 * random()) / columns - 0.5;
      data[base + 5 + 2 * j] = (Math.floor(cell / columns) + 0.08 + 0.84 * random()) / rows - 0.5;
    }
  }
  return data;
}

// Rasterize the live controls at their measured positions, so the escaping
// sparks can trace the type and borders before the HTML becomes interactive.
// Use a compact per-control scratch canvas instead of allocating a full-viewport surface.
function labelTargets(result: Float32Array) {
  const w = innerWidth,
    h = innerHeight;
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  const random = generator(125);
  const points: number[] = [];
  for (const el of document.querySelectorAll<HTMLElement>(
    ".brand,.tools .action,#menu,#sound,#advance,.progress button",
  )) {
    const rect = el.getBoundingClientRect();
    if (!rect.width || !rect.height) continue;
    const { left: x, top: y, width, height } = rect;
    const ox = Math.floor(x);
    const oy = Math.floor(y);
    const rw = Math.ceil(x + width) - ox;
    const rh = Math.ceil(y + height) - oy;
    if (rw <= 0 || rh <= 0) continue;
    if (canvas.width < rw) canvas.width = rw;
    if (canvas.height < rh) canvas.height = rh;
    ctx.clearRect(0, 0, rw, rh);
    ctx.save();
    ctx.translate(-ox, -oy);
    ctx.strokeStyle = ctx.fillStyle = "#fff";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    const style = getComputedStyle(el);
    const cy = y + height / 2;
    if (el.matches(".action")) {
      ctx.beginPath();
      ctx.roundRect(x + 0.5, y + 0.5, width - 1, height - 1, height / 2);
      ctx.stroke();
    }
    if (el.matches(".brand")) {
      const mark = el.querySelector("img")!;
      const box = mark.getBoundingClientRect();
      if (mark.naturalWidth) ctx.drawImage(mark, box.x, box.y, box.width, box.height);
    } else if (el.id === "menu") {
      for (const bar of el.querySelectorAll("span")) {
        const box = bar.getBoundingClientRect();
        ctx.fillRect(box.x, box.y, box.width, box.height);
      }
    } else if (el.matches(".progress button")) {
      ctx.fillRect(x, cy, width, 1);
    } else {
      ctx.font = style.fontWeight + " " + style.fontSize + " " + style.fontFamily;
      ctx.letterSpacing = style.letterSpacing === "normal" ? "0px" : style.letterSpacing;
      // The opening resolves into the scroll prompt, after the skip action has gone.
      const textSource = el.id === "advance" ? el.querySelector(".prompts span:nth-child(2)")! : el;
      for (const node of textSource.childNodes) {
        if (node.nodeType !== Node.TEXT_NODE || !node.textContent?.trim()) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        const bounds = range.getBoundingClientRect();
        ctx.fillText(node.textContent.trim(), bounds.left + bounds.width / 2, cy + 1, bounds.width);
      }
      for (const icon of el.querySelectorAll("svg")) {
        const box = icon.getBoundingClientRect();
        const view = icon.viewBox.baseVal;
        if (!box.width || !view.width || getComputedStyle(icon).opacity === "0") continue;
        ctx.save();
        ctx.translate(box.x, box.y);
        ctx.scale(box.width / view.width, box.height / view.height);
        ctx.translate(-view.x, -view.y);
        for (const path of icon.querySelectorAll("path")) ctx.fill(new Path2D(path.getAttribute("d")!));
        ctx.restore();
      }
    }
    ctx.restore();
    const mask = ctx.getImageData(0, 0, rw, rh).data;
    for (let i = 0; i < rw * rh; i++) {
      if (mask[i * 4 + 3] > 64) {
        points.push((ox + (i % rw) - w / 2) / h, (oy + Math.floor(i / rw)) / h - 0.5);
      }
    }
  }
  const pairCount = points.length / 2;
  for (let i = 0; i < labelCount * 2; i++) {
    const pick = pairCount > 0 ? Math.floor(random() * pairCount) * 2 : -1;
    const base = i * 4;
    result[base] = pick >= 0 ? points[pick] : 0;
    result[base + 1] = pick >= 0 ? points[pick + 1] : 0;
  }
}

export function projectedHeight(aspect: number, ratio: number) {
  return aspect <= 1 ? aspect / ratio : Math.max(1, aspect / ratio);
}

// Route each fan of the burst to nearby edges in the visible crop. Store the
// tangent too, so a moving spark can turn into a brush stroke on arrival.
export function openingTargets(frame: HTMLImageElement, strands: Float32Array) {
  const { w, h, seeds, dx, dy } = cachedContours(frame, 640);
  const result = new Float32Array(count * 8);
  const sectors = Array.from({ length: 32 }, (): number[] => []);
  const tau = 2 * Math.PI;
  function sector(angle: number) {
    return sectors[Math.floor(((angle / tau + 1) % 1) * sectors.length)];
  }
  const aspect = innerWidth / innerHeight;
  const ratio = frame.naturalWidth / frame.naturalHeight;
  const height = projectedHeight(aspect, ratio);
  const width = height * ratio;
  const random = generator(194);
  for (let idx = 0; idx < seeds.length; idx++) {
    const i = seeds[idx];
    const x = (((i % w) + 0.5) / w - 0.5) * width;
    const y = ((Math.floor(i / w) + 0.5) / h - 0.5) * height;
    if (Math.abs(x) < aspect / 2 && Math.abs(y) < 0.5) sector(Math.atan2(y, x / aspect)).push(i);
  }
  for (let i = labelCount * 8; i < result.length; i += 8) {
    for (let offset = 0; offset <= 4; offset += 4) {
      // Match launch() at each end of the strand (u = .25 or .75).
      const angle = (strands[i] + (1 + offset / 2) * strands[i + 1]) * tau;
      const bin = sector(angle + (random() - 0.5) * 1.2);
      const k = bin[Math.floor(random() * bin.length)];
      const j = i + offset;
      if (k === undefined) {
        result[j] = strands[i + 4 + offset / 2] * aspect;
        result[j + 1] = strands[i + 5 + offset / 2] * Math.min(height, 1);
        result[j + 2] = 1;
        result[j + 3] = 0;
        continue;
      }
      result[j] = (((k % w) + random()) / w - 0.5) * width;
      result[j + 1] = ((Math.floor(k / w) + random()) / h - 0.5) * height;
      result[j + 2] = dx[k];
      result[j + 3] = dy[k];
    }
  }
  labelTargets(result);
  return result;
}
