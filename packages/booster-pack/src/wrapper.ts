import { localPrintFonts as local, type PackPrint, type PackTier } from "./pack-print";
import { strike } from "./imprint";
type Ctx = CanvasRenderingContext2D;
type Image = HTMLImageElement | ImageBitmap | null;
let fonts: Promise<void> | undefined;
export function loadPrintFonts() {
  const base =
    (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ?? "/";
  return (fonts ??= Promise.all(
    Object.entries({
      Caps: local ? "cards/beleren-sc" : "lora",
      Book: local ? "cards/beleren-bold" : "lora",
      Italic: local ? "cards/mplantin-italic" : "lora",
      Label: local ? "cards/gotham-medium" : "albert-sans",
    }).map(async ([face, file]) => {
      const weight =
        face === "Caps" || face === "Book" ? 700 : face === "Label" ? 600 : 400;
      // Chromium implements the variable font descriptor ahead of lib.dom.
      const descriptors: FontFaceDescriptors & { variationSettings?: string } =
        local ? {} : { variationSettings: `"wght" ${weight}` };
      const font = await new FontFace(
        face,
        `url("${base}fonts/${file}.woff2")`,
        descriptors,
      ).load();
      document.fonts.add(font);
    }),
  )
    .then(() => {})
    .catch((error) => {
      fonts = undefined;
      throw error;
    }));
}
export function defaultCount(tier: PackTier) {
  return (
    { play: 14, set: 12, jumpstart: 20, draft: 15, collector: 15, vintage: 15 }[
      tier
    ] + " cards"
  );
}
export function paintFilm(
  g: Ctx,
  f: Ctx,
  pic: Image,
  icon: Image,
  print: PackPrint & { tier: PackTier; cardCountText: string },
  w: number,
  seal: number,
) {
  const W = w * 2,
    h = W;
  const s = w / 1024,
    collector = print.tier === "collector";
  const [night, edge, foil, hi] = (
    {
      play: ["#071b21", "#173f39", "#e0b462", "#ffefbf"],
      collector: ["#101a38", "#233c64", "#9ed4ef", "#f2feff"],
      draft: ["#161326", "#392544", "#d2c2d7", "#fff7ef"],
      set: ["#0b182c", "#233656", "#adc6dd", "#effdff"],
      jumpstart: ["#1b1531", "#4c2a40", "#d9a968", "#fff0c7"],
      vintage: ["#291913", "#603527", "#e0a85c", "#fff1c6"],
    } as const
  )[print.tier];
  const gradient = (
    ctx: Ctx,
    a: number,
    b: number,
    c: number,
    d: number,
    stops: [number, string][],
  ) => {
    const l = ctx.createLinearGradient(a * w, b * h, c * w, d * h);
    for (const [x, col] of stops) l.addColorStop(x, col);
    return l;
  };
  const ink = (
    ctx: Ctx,
    color: string | CanvasGradient,
    x: number,
    y: number,
    dx: number,
    dy: number,
  ) => {
    ctx.fillStyle = color;
    ctx.fillRect(x * w, y * h, dx * w, dy * h);
  };
  for (const ctx of [g, f]) ctx.save();
  ink(g, night, 0, 0, 2, 1);
  ink(
    g,
    gradient(g, 0, 0, 0, 1, [
      [0, night],
      [0.5, edge],
      [1, night],
    ]),
    1,
    0,
    1,
    1,
  );
  ink(g, "#03061090", 1.496, 0, 0.008, 1);
  ink(f, "rgb(66,62,165)", 1, 0, 1, 1);
  g.fillStyle = "#e5e6df";
  g.font = 26 * s + "px Label";
  g.textAlign = "center";
  [print.setName, print.kind + " Â· " + print.cardCountText].forEach(
    (line, j) => g.fillText(line, 1.5 * w, h * 0.57 + j * 44 * s, 0.88 * w),
  );
  ink(f, collector ? "rgb(186,98,109)" : "rgb(66,92,51)", 0, 0, 1, 1);
  if (pic) {
    const scale = Math.max(w / pic.width, (h * 0.746) / pic.height);
    const width = pic.width * scale,
      height = pic.height * scale;
    g.save();
    g.beginPath();
    g.rect(0, seal, w, h - 2 * seal);
    g.clip();
    g.drawImage(
      pic,
      (w - width) * 0.5,
      h * 0.084 + (h * 0.746 - height) * 0.47,
      width,
      height,
    );
    g.restore();
  }
  const falloff = gradient(g, 0, 0.08, 0, 0.83, [
    [0, night + "ec"],
    [0.154, night + "25"],
    [0.31, night + "00"],
    [0.485, night + "00"],
    [0.665, night + "76"],
    [0.805, night + "e9"],
    [0.94, night],
    [1, night],
  ]);
  ink(g, falloff, 0, 0, 1, 1);
  ink(
    g,
    gradient(g, 0, 0, 1, 0, [
      [0, night + "84"],
      [0.17, night + "00"],
      [0.84, night + "00"],
      [1, night + "84"],
    ]),
    0,
    0,
    1,
    1,
  );
  ink(
    g,
    gradient(g, 0, 0.71, 0, 0.936, [
      [0, edge + "00"],
      [0.81, edge + "b6"],
      [1, night],
    ]),
    0,
    0.71,
    1,
    0.22,
  );
  for (const top of [true, false]) {
    const y = top ? 0 : h - seal;
    const surface = gradient(g, 0, y / h, 0, (y + seal) / h, [
      [0, night],
      [0.08, edge],
      [0.32, edge],
      [0.66, edge],
      [0.896, night],
      [1, edge],
    ]);
    g.fillStyle = surface;
    g.fillRect(0, y, W, seal);
    for (let x = 0; x < W; x += s * 15) {
      g.fillStyle = hi + "37";
      g.fillRect(x, y, 5 * s, seal);
      g.fillStyle = "#00081756";
      g.fillRect(x + 6 * s, y, 3 * s, seal);
    }
    f.fillStyle = "rgb(105,94,185)";
    f.fillRect(0, y, W, seal);
    const t = top ? seal : h - seal;
    g.fillStyle = foil;
    g.fillRect(0, t - 2 * s, W, 4 * s);
    f.fillStyle = "rgb(110,58,218)";
    f.fillRect(0, t - 2 * s, W, 4 * s);
  }
  const size = Math.round(w * 0.241);
  if (icon) {
    strike(
      g,
      icon,
      Math.round((w - size) / 2),
      Math.round(0.597 * h - size / 2),
      size,
      [foil, hi, foil, hi, foil],
    );
  }
  if (icon)
    for (const dir of [-1, 1]) {
      const x = 0.5 + dir * 0.144,
        end = 0.5 + dir * 0.368;
      const rule = gradient(g, x, 0, end, 0, [
        [0, hi],
        [1, foil + "00"],
      ]);
      ink(g, rule, x, 0.5965, end - x, 0.0016);
      g.save();
      g.translate(x * w, 0.5973 * h);
      g.rotate(Math.PI / 4);
      g.fillStyle = foil;
      g.fillRect(-5 * s, -5 * s, 10 * s, 10 * s);
      g.restore();
    }
  function words(
    t: string,
    y: number,
    font: string,
    max: number,
    fill: string,
    foil = false,
  ) {
    for (const ctx of foil ? [g, f] : [g]) {
      ctx.save();
      ctx.font = font;
      ctx.textAlign = "center";
      ctx.textBaseline = "alphabetic";
      const metrics = ctx.measureText(t),
        Y =
          y * h +
          (metrics.actualBoundingBoxAscent - metrics.actualBoundingBoxDescent) /
            2;
      if (ctx === g) {
        ctx.shadowColor = "#04070f";
        ctx.shadowBlur = s * 8;
        ctx.shadowOffsetY = 3 * s;
      }
      ctx.fillStyle = ctx === g ? fill : "rgb(103,68,140)";
      ctx.fillText(t, w / 2, Y, w * max);
      ctx.restore();
    }
  }
  const title = print.setName.trim(),
    kind = print.kind.toUpperCase().trim(),
    count = print.cardCountText.toUpperCase();
  words(title, 0.712, 132 * s + "px Caps", 0.861, "#fff7e4", true);
  ink(
    g,
    gradient(g, 0.136, 0, 0.864, 0, [
      [0, foil + "00"],
      [0.44, foil],
      [0.57, hi],
      [1, foil + "00"],
    ]),
    0.136,
    0.775,
    0.728,
    0.0018,
  );
  g.letterSpacing = 5 * s + "px";
  words(kind, 0.818, 47 * s + "px Label", 0.824, hi);
  g.letterSpacing = 4 * s + "px";
  words(count, 0.87, 39 * s + "px Label", 0.56, "#fcf9e9");
  for (const ctx of [g, f]) ctx.restore();
}
