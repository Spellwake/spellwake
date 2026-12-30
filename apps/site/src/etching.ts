import { contours, generator } from "./fields";

const yieldFrame = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

// Bake a fine drawing for the front card once. The print rides on its sleeve during the gather.
export async function etchCard(
  canvas: HTMLCanvasElement,
  source: HTMLImageElement,
  signal?: AbortSignal,
) {
  try {
    await source.decode();
  } catch {
    return;
  }
  if (signal?.aborted) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const { w, h, dx, dy, seeds } = contours(source, 480),
    random = generator(390);
  await yieldFrame();
  if (signal?.aborted) return;
  canvas.width = w;
  canvas.height = h;
  ctx.fillStyle = "#110f0e";
  ctx.fillRect(0, 0, w, h);
  const color = ctx.createLinearGradient(0, 0, w * 0.48, h);
  color.addColorStop(0, "#f4b55a");
  color.addColorStop(0.38, "#ffe5ac");
  color.addColorStop(0.62, "#ed9c3f");
  color.addColorStop(1, "#c57532");
  ctx.globalCompositeOperation = "lighter";
  ctx.strokeStyle = color;
  for (let group = 0; group < 32; group++) {
    if (group > 0 && group % 4 === 0) {
      await yieldFrame();
      if (signal?.aborted) return;
    }
    ctx.lineWidth = group < 3 ? 3 : 0.92;
    ctx.globalAlpha = group < 3 ? 0.07 : 0.24;
    ctx.beginPath();
    for (let i = 0; i < 125; i++) {
      const index = seeds[Math.floor(random() * seeds.length)];
      let x = index % w,
        y = Math.floor(index / w);
      ctx.moveTo(x, y);
      let vx = dx[index],
        vy = dy[index];
      for (let j = 0; j < 16; j++) {
        const k = Math.round(x) + Math.round(y) * w;
        const sign = vx * dx[k] + vy * dy[k] < 0 ? -1 : 1;
        vx = vx * 0.64 + dx[k] * sign * 0.36;
        vy = vy * 0.64 + dy[k] * sign * 0.36;
        x += vx * 1.8;
        y += vy * 1.8;
        if (x <= 0 || x >= w - 1 || y <= 0 || y >= h - 1) break;
        ctx.lineTo(x, y);
      }
    }
    ctx.stroke();
  }
}
