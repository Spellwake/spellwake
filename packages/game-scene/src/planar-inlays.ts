import { CanvasTexture } from "three";

interface Mark {
  width: number;
  height: number;
  d: string;
}

declare const __SPELLWAKE_PLANAR_MARKS__: readonly (Mark | null)[];

// Two masks in one atlas. Red is the face, green the burnished shoulder,
// blue the wider channel cut into the stone. Mipmaps keep fine tips visible
// when the die is presented at the size of the match control.
export function planarInlays() {
  if (typeof document === "undefined") return null;
  const marks = typeof __SPELLWAKE_PLANAR_MARKS__ === "undefined" ? [] : __SPELLWAKE_PLANAR_MARKS__;
  const size = 512;
  const canvas = document.createElement("canvas");
  canvas.width = size * 2;
  canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = "black";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  for (let i = 0; i < 2; i++) {
    ctx.save();
    ctx.translate((i + .5) * size, .5 * size);
    const mark = marks[i];
    ctx.fillStyle = "white";
    if (mark) {
      const scale = size * .635 / Math.max(mark.width, mark.height);
      ctx.scale(scale, scale);
      ctx.translate(-mark.width / 2, -mark.height / 2);
      const path = new Path2D(mark.d);
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      for (const [radius, color] of [[9, "#0000ff"], [5, "#00ffff"], [2, "#ffffff"]] as const) {
        ctx.lineWidth = 2 * radius / scale;
        ctx.strokeStyle = color;
        ctx.stroke(path);
      }
      ctx.fill(path);
    } else {
      // Source-only builds can still identify both outcomes without artwork.
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.font = i ? "bold 94px serif" : "bold 164px serif";
      ctx.fillText(i ? "CHAOS" : "PW", 0, 0);
    }
    ctx.restore();
  }
  const atlas = new CanvasTexture(canvas);
  atlas.name = "Planar engravings";
  atlas.flipY = false;
  return atlas;
}
