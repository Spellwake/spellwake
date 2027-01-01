import * as T from "three";
import { strike, pressPlates } from "@spellwake/booster-pack/three";
import type { Media } from "./print-media";
export type PanelTextLayout = {
  readonly lines: readonly string[];
  readonly size: number;
};

/**
 * Compute balanced multi-line wrapping and proportional font scaling so long
 * product names never get crushed horizontally into narrow distorted text.
 */
export function layoutPanelText(
  raw: string,
  maxWidth: number,
  baseSize: number,
  measure: (text: string, size: number) => number,
  options?: { maxLines?: number; minScale?: number; maxCompress?: number },
): PanelTextLayout {
  const text = raw.trim().replace(/\s+/g, " ");
  if (!text) return { lines: [], size: baseSize };
  const maxLines = Math.max(1, options?.maxLines ?? 1);
  const minScale = options?.minScale ?? 0.52;
  const maxCompress = options?.maxCompress ?? 0.92;
  const fitWidth = maxWidth / maxCompress;

  const singleW = measure(text, baseSize);
  if (singleW <= fitWidth || maxLines === 1) {
    const scale =
      singleW > fitWidth
        ? Math.max(minScale, maxWidth / Math.max(1, singleW))
        : 1;
    return { lines: [text], size: baseSize * scale };
  }

  const tokens = text.split(" ");
  if (tokens.length <= 1) {
    const scale = Math.max(minScale, maxWidth / Math.max(1, singleW));
    return { lines: [text], size: baseSize * scale };
  }

  // Evaluate balanced 2-line splits minimizing the wider line.
  let best2: { lines: [string, string]; widest: number } | null = null;
  for (let split = 1; split < tokens.length; split++) {
    const a = tokens.slice(0, split).join(" ");
    const b = tokens.slice(split).join(" ");
    const widest = Math.max(measure(a, baseSize), measure(b, baseSize));
    if (!best2 || widest < best2.widest) {
      best2 = { lines: [a, b], widest };
    }
  }

  const singleScale = Math.max(minScale, maxWidth / Math.max(1, singleW));
  const twoScale = best2
    ? Math.min(1, Math.max(minScale, maxWidth / Math.max(1, best2.widest)))
    : 0;

  if (best2 && (best2.widest * twoScale <= fitWidth || maxLines < 3)) {
    if (twoScale >= singleScale * 1.05 || singleW * singleScale > fitWidth) {
      return { lines: best2.lines, size: baseSize * twoScale };
    }
    return { lines: [text], size: baseSize * singleScale };
  }

  // Optional 3-line balanced split for very long titles (e.g., 80+ char Secret Lairs).
  let best3: { lines: [string, string, string]; widest: number } | null = null;
  if (maxLines >= 3 && tokens.length >= 3) {
    for (let i = 1; i < tokens.length - 1; i++) {
      const a = tokens.slice(0, i).join(" ");
      const wa = measure(a, baseSize);
      for (let j = i + 1; j < tokens.length; j++) {
        const b = tokens.slice(i, j).join(" ");
        const c = tokens.slice(j).join(" ");
        const widest = Math.max(wa, measure(b, baseSize), measure(c, baseSize));
        if (!best3 || widest < best3.widest) {
          best3 = { lines: [a, b, c], widest };
        }
      }
    }
  }
  if (best3) {
    const threeScale = Math.min(
      1,
      Math.max(minScale, maxWidth / Math.max(1, best3.widest)),
    );
    if (!best2 || threeScale > twoScale * 1.05) {
      return { lines: best3.lines, size: baseSize * threeScale };
    }
  }
  if (best2) {
    return { lines: best2.lines, size: baseSize * twoScale };
  }
  return { lines: [text], size: baseSize * singleScale };
}

/**
 * Resolve eyebrow/title/subtitle for `collector_vault_box` ("anthology" panel).
 * Only actual Commander Anthology volumes use the classic "Commander / Anthology"
 * lockup; all other box sets, tins, starter collections, and deluxe boxes display
 * their own set name and product badge.
 */
export function vaultPanelCopy(
  name: string,
  kind: string,
  setName: string,
): { eyebrow: string; heading: string; subtitle: string } {
  const cleanName = name.trim();
  const cleanKind = kind.trim();
  const cleanSet = setName.trim();
  if (/commander\s+anthology/i.test(cleanSet) || /^commander\s+anthology$/i.test(cleanKind)) {
    const rest = cleanSet.replace(/^commander\s+anthology\s*/i, "").trim();
    return {
      eyebrow: "Commander",
      heading: "Anthology",
      subtitle: rest || (cleanSet.slice(cleanName.length).trim()),
    };
  }
  const eyebrow =
    cleanKind && cleanKind.toLowerCase() !== cleanName.toLowerCase()
      ? cleanKind
      : "Collector Edition";
  const subtitle =
    cleanSet.length > cleanName.length &&
    cleanSet.toLowerCase().startsWith(cleanName.toLowerCase())
      ? cleanSet.slice(cleanName.length).replace(/^[\s:–-]+/, "").trim()
      : "";
  return {
    eyebrow,
    heading: cleanName || cleanSet || "Collector Edition",
    subtitle:
      subtitle && subtitle.toLowerCase() !== eyebrow.toLowerCase()
        ? subtitle
        : "",
  };
}

/**
 * Only apply the Alpha/Revised/Unlimited split ("LIMITED" big, "EDITION" small)
 * to classic edition titles; modern sets like "Star Trek" stay unified.
 */
export function splitAntiqueTitle(
  name: string,
  deckName: string,
): { primary: string; secondary: string } {
  const cleanName = name.trim();
  const classic = cleanName.match(/^(\S+)\s+((?:edition\b.*|alpha|beta))$/i);
  if (classic) {
    return { primary: classic[1]!, secondary: classic[2]! };
  }
  const cleanDeck = deckName.trim();
  const secondary =
    cleanDeck && cleanDeck.toLowerCase() !== cleanName.toLowerCase()
      ? cleanDeck
      : "";
  return { primary: cleanName, secondary };
}

/**
 * Compute Secret Lair "paper" panel mark bounds and title anchor so the set
 * symbol never overlaps the title regardless of canvas aspect ratio.
 */
export function secretLairPaperGeometry(aspect: number): {
  markY: number;
  markW: number;
  markBottomY: number;
  titleY: number;
  subtitleY: number;
} {
  const markY = 0.325;
  const markW = Math.min(0.36, 0.25 / Math.max(0.25, aspect));
  // strike() pads the square die by 12.5% on each side for embossing/shadow.
  const markBottomY = markY + (markW * aspect * 0.5) * 1.125;
  return {
    markY,
    markW,
    markBottomY,
    titleY: 0.585,
    subtitleY: 0.715,
  };
}

function foldedPaper(media: Media, textures: Set<T.Texture>, side: number) {
  const { pic, theme } = media;
  const cool = theme.toLowerCase() === "blue";
  const paper = document.createElement("canvas");
  const w = 384,
    h = 1536;
  paper.width = w;
  paper.height = h;
  const g = paper.getContext("2d")!;
  const wash = (x: number, y: number, stops: [number, string][]) => {
    const p = g.createLinearGradient(0, 0, w * x, h * y);
    for (const [v, c] of stops) p.addColorStop(v, c);
    g.fillStyle = p;
    g.fillRect(0, 0, w, h);
  };
  wash(
    1,
    0,
    cool
      ? [
          [0, "#39536a"],
          [0.048, "#6e899b"],
          [0.29, "#a2c6d9"],
          [0.75, "#d3ecf8"],
          [1, "#a4c7da"],
        ]
      : [
          [0, "#a89a84"],
          [0.044, "#d5c7ac"],
          [0.22, "#e4d9c3"],
          [0.61, "#f7efda"],
          [0.92, "#fffbeb"],
          [0.97, "#f3ebdc"],
          [1, "#d7cbb8"],
        ],
  );
  g.save();
  g.globalAlpha = 0.185;
  g.filter = "blur(28px) saturate(1.35)";
  if (pic) {
    const strip = pic.width * 0.149;
    g.drawImage(
      pic,
      side < 0 ? pic.width * 0.254 : pic.width * 0.597,
      0,
      strip,
      pic.height,
      -32,
      -65,
      w + 65,
      h + 130,
    );
  }
  g.restore();
  wash(0, 1, [
    [0, "#47364384"],
    [0.1, "#59433546"],
    [0.295, "#fffffa1a"],
    [0.46, side < 0 ? "#fffff029" : "#ffdd8b38"],
    [0.666, "#fffffe29"],
    [0.84, "#c9b69222"],
    [1, "#3c394988"],
  ]);
  wash(1, 0, [
    [0, "#57453551"],
    [0.085, "#604a290e"],
    [0.56, "#fffcf640"],
    [0.875, "#fffef86b"],
    [1, "#ece7dd35"],
  ]);
  const map = new T.CanvasTexture(paper);
  map.flipY = false;
  map.colorSpace = T.SRGBColorSpace;
  map.anisotropy = 8;
  textures.add(map);
  return map;
}

export function inkFactory(i: number, media: Media, textures: Set<T.Texture>) {
  const { pic, alt, icon, skin, edition } = media;
  const cache = new Map<string, T.Texture>();
  const { name, kind, theme, qty, deckName, packType, sku } = media;
  const dark = i === 21 ? "#15131b" : i === 22 ? "#11151c" : [
    "",
    "#0b1a2a",
    "#092221",
    "#091f22",
    "#0b162c",
    "#092325",
    "#061c20",
    "#151325",
    "#0a1930",
    "#172132",
    "#09212a",
    "#220e16",
    "#081923",
    "#29151a",
    "#12142b",
    "#0d2536",
  ][i] ?? "#" + skin.trimColor.toString(16).padStart(6, "0");
  const tone = [
    "",
    "#46556a",
    "#165342",
    "#164b39",
    "#215271",
    "#0e5b55",
    "#11523d",
    "#843925",
    "#224674",
    "#304357",
    "#00635f",
    "#91271a",
    "#155556",
    "#833e2e",
    "#8d3321",
    "#18374c",
  ][i] ?? "#" + skin.primaryColor.toString(16).padStart(6, "0");
  const metal: readonly [string, string, string, string] =
    i === 4 || i === 1 || i === 8 || i === 18 || i === 22
      ? ["#d6edff", "#87a8cc", "#f8ffff", "#aecbe6"]
      : i === 12
        ? ["#aefff2", "#58b6b1", "#f2ffe5", "#7bcfbe"]
        : ["#fbe4a1", "#b4894b", "#fff1c5", "#d6a35b"];
  const paper = "#fff6df";
  return function ink(style: string, aspect: number, index = 0) {
    const key = [style, aspect, index].join();
    const existing = cache.get(key);
    if (existing) return existing;
    if (style === "fold") return foldedPaper(media, textures, index);
    const c = document.createElement("canvas"),
      negative = document.createElement("canvas");
    const dim = skin.thumbnailMode
      ? 512
      : [
            "art",
            "case",
            "side",
            "spine",
            "cap",
            "tray",
            "deck",
            "label",
            "retail",
            "drop",
            "rules",
            "leaves",
            "lairLining",
            "inside",
            "storage",
          ].includes(style)
        ? 1280
        : 1920;
    let W = Math.round(dim * Math.min(1, aspect)),
      H = Math.round(dim * Math.min(1, 1 / aspect));
    c.width = negative.width = W;
    c.height = negative.height = H;
    const g = c.getContext("2d")!,
      mask = negative.getContext("2d")!;
    mask.fillStyle = "black";
    mask.fillRect(0, 0, W, H);
    let marked = false;
    function rect(
      x: number,
      y: number,
      w: number,
      h: number,
      col: string | CanvasGradient,
    ) {
      g.fillStyle = col;
      g.fillRect(x * W, y * H, w * W, h * H);
    }
    function grad(
      x1: number,
      y1: number,
      x2: number,
      y2: number,
      stops: [number, string][],
    ) {
      const a = g.createLinearGradient(x1 * W, y1 * H, x2 * W, y2 * H);
      for (let [k, v] of stops) a.addColorStop(k, v);
      return a;
    }
    const blend = (a: string, b: string, c: string) =>
      grad(0, 0, 1, 0, [
        [0, a],
        [0.5, b],
        [1, c],
      ]);
    function coat(xs: [number, number][]) {
      rect(
        0,
        0,
        1,
        1,
        grad(
          0,
          0,
          0,
          1,
          xs.map(([u, a]) => [
            u,
            dark +
              Math.round(a * 255)
                .toString(16)
                .padStart(2, "0"),
          ]),
        ),
      );
    }
    function cover(
      img: Media["pic"],
      x = 0,
      y = 0,
      w = 1,
      h = 1,
      fx = 0.5,
      fy = 0.5,
    ) {
      if (!img) return;
      const a = Math.max((w * W) / img.width, (h * H) / img.height),
        sw = (w * W) / a,
        sh = (h * H) / a;
      g.drawImage(
        img,
        (img.width - sw) * fx,
        (img.height - sh) * fy,
        sw,
        sh,
        x * W,
        y * H,
        w * W,
        h * H,
      );
    }
    function edge(a = 0.65) {
      const v = g.createRadialGradient(
        0.5 * W,
        0.42 * H,
        0.16 * W,
        0.5 * W,
        0.42 * H,
        0.69 * Math.max(W, H),
      );
      v.addColorStop(0, dark + "00");
      v.addColorStop(1, dark);
      g.save();
      g.globalAlpha = a;
      rect(0, 0, 1, 1, v);
      g.restore();
    }
    function foil(x: number, y: number, w: number, h: number) {
      return grad(x - w * 0.41, y - h * 0.27, x + w * 0.41, y + h * 0.47, [
        [0, metal[3]],
        [0.17, metal[0]],
        [0.34, metal[2]],
        [0.49, metal[3]],
        [0.59, metal[0]],
        [0.82, metal[2]],
        [1, metal[3]],
      ]);
    }

    function words(
      str: string,
      x: number,
      y: number,
      h: number,
      limit: number,
      f = "Book",
      col = paper,
      space = 0,
      press = false,
      shade = true,
      maxLines = 1,
    ) {
      const baseSize = h * H;
      const maxWidthPx = limit * W;
      const measure = (text: string, size: number) => {
        g.save();
        g.font = size + "px " + f;
        g.letterSpacing = space * size + "px";
        const width = g.measureText(text).width;
        g.restore();
        return width;
      };
      const layout = layoutPanelText(str, maxWidthPx, baseSize, measure, {
        maxLines,
        minScale: maxLines > 1 ? 0.46 : 0.56,
      });
      if (layout.lines.length === 0) return;
      const size = layout.size;
      const lineStep = size * 1.14;
      const blockSpan = lineStep * (layout.lines.length - 1);
      if (press) marked = true;
      for (const ctx of press ? [g, mask] : [g]) {
        ctx.save();
        ctx.font = size + "px " + f;
        ctx.letterSpacing = space * size + "px";
        ctx.textAlign = "center";
        ctx.textBaseline = "alphabetic";
        ctx.translate(space * size * 0.5, 0);
        for (const [lineIdx, line] of layout.lines.entries()) {
          const m = ctx.measureText(line),
            width = Math.min(m.width, maxWidthPx);
          const centerY = y * H - blockSpan * 0.5 + lineIdx * lineStep;
          const Y =
            centerY +
            0.5 * (m.actualBoundingBoxAscent - m.actualBoundingBoxDescent);
          if (ctx === g && shade) {
            ctx.lineJoin = "round";
            ctx.lineWidth = 0.052 * size;
            ctx.strokeStyle = dark + "b8";
            ctx.shadowColor = "#020a0f";
            ctx.shadowOffsetY = size * 0.045;
            ctx.shadowBlur = 0.103 * size;
            ctx.strokeText(line, x * W, Y, maxWidthPx);
            ctx.shadowColor = "transparent";
          }
          ctx.fillStyle =
            ctx === mask
              ? "#fff"
              : press
                ? foil(x, centerY / H, width / W, size / H)
                : col;
          ctx.fillText(line, x * W, Y, maxWidthPx);
        }
        ctx.restore();
      }
    }
    const caps = (
      t: string,
      x: number,
      y: number,
      h: number,
      w = 0.86,
      color = paper,
      track = 0.148,
    ) =>
      words(t.toUpperCase(), x, y, h, w, "Label", color, track, false, false);
    const display = (
      t: string,
      x: number,
      y: number,
      h: number,
      w = 0.88,
      gilt = false,
      maxLines = 2,
    ) => words(t, x, y, h, w, "Caps", paper, 0.005, gilt, true, maxLines);
    function mark(x: number, y: number, w: number, how = "foil") {
      const d = Math.round(w * W),
        left = Math.round(x * W - d / 2),
        top = Math.round(y * H - d / 2);
      return strike(
        g,
        icon,
        left,
        top,
        d,
        [metal[3], metal[0], metal[2], metal[3], metal[0], metal[2], metal[3]],
        how === "foil" ? null : how,
      );
    }
    function rule(x: number, y: number, w: number, alpha = 1) {
      g.save();
      g.globalAlpha = alpha;
      rect(
        x - w * 0.5,
        y,
        w,
        1.9 / Math.min(1440, H),
        blend(metal[1], metal[2], metal[1]),
      );
      g.restore();
    }
    function crest(x: number, y: number, w: number, span = 0.69) {
      const gap = w * 0.625;
      for (const sign of [-1, 1]) {
        const s = x + sign * gap,
          t = x + (sign * span) / 2;
        g.fillStyle = grad(s, y, t, y, [
          [0, metal[0]],
          [1, metal[1] + "27"],
        ]);
        g.beginPath();
        g.moveTo(s * W, y * H - W * 0.00175);
        g.lineTo(t * W, y * H);
        g.lineTo(s * W, y * H + W * 0.00175);
        g.fill();
        g.save();
        g.translate((s - sign * 0.014) * W, y * H);
        g.rotate(Math.PI * 0.25);
        g.fillStyle = metal[0];
        g.fillRect(-0.0045 * W, -0.0045 * W, 0.009 * W, 0.009 * W);
        g.restore();
      }
      mark(x, y, w);
    }
    function band(t: string, y = 0.898, h = 1 - y) {
      rect(0, y, 1, h, blend(dark, tone, dark));
      rule(0.5, y, 1, 0.9);
      caps(t, 0.5, y + h * 0.51, h * 0.35, 0.87, paper, 0.19);
    }
    function turn(draw: () => void) {
      for (const ctx of [g, mask]) {
        ctx.save();
        ctx.translate(0, H);
        ctx.rotate(-Math.PI / 2);
      }
      [W, H] = [H, W];
      draw();
      [W, H] = [H, W];
      g.restore();
      mask.restore();
    }
    function stock() {
      rect(0, 0, 1, 1, dark);
      g.save();
      g.globalAlpha = 0.17;
      cover(alt);
      g.restore();
      coat([
        [0, 0.56],
        [0.42, 0.12],
        [1, 0.86],
      ]);
    }
    function ribbon(t: string, stop = 1) {
      const gap = 0.083;
      rect(
        1 - gap,
        0,
        gap,
        1,
        grad(0, 0, 0, 1, [
          [0, dark],
          [0.5, tone],
          [1, dark],
        ]),
      );
      rect(1 - gap, 0, 0.002, 1, metal[3]);
      turn(() => caps(t, 1 - stop / 2, 0.959, 0.032, stop * 0.81, paper, 0.16));
    }
    function border(x: number, y: number, w: number, h: number) {
      const cut = Math.min(W, H) * 0.037;
      g.save();
      g.lineWidth = 0.0022 * Math.min(W, H);
      g.strokeStyle = foil(0.5, 0.5, 1, 1);
      g.beginPath();
      const a = x * W,
        b = y * H,
        c = (x + w) * W,
        d = (y + h) * H;
      for (const [u, v] of [
        [a, b + cut],
        [a + cut, b],
        [c - cut, b],
        [c, b + cut],
        [c, d - cut],
        [c - cut, d],
        [a + cut, d],
        [a, d - cut],
      ] as const)
        g.lineTo(u, v);
      g.closePath();
      g.stroke();
      g.restore();
    }
    stock();

    if (style === "lairCover" || style === "lairLining") {
      const lining = style === "lairLining";
      cover(lining ? alt : pic, 0, 0, 1, 1, 0.5, 0.46);
      edge(0.82);
      coat([[0, 0.22], [0.28, 0.26], [0.58, 0.77], [1, 0.97]]);
      border(0.039, 0.061, 0.922, 0.878);
      if (lining) {
        crest(0.5, 0.225, 0.105);
        caps(kind, 0.5, 0.389, 0.047, 0.76, metal[0], 0.26);
      } else {
        crest(0.5, 0.305, 0.159, 0.73);
        display(name, 0.5, 0.582, 0.104, 0.79, true, 3);
        rule(0.5, 0.786, 0.43);
        caps(kind, 0.5, 0.849, 0.039, 0.75, metal[0], 0.22);
      }
    } else if (style === "lairSpine") {
      rule(0.5, 0.084, 0.942);
      mark(0.084, 0.469, 0.088);
      caps(skin.setCode, 0.914, 0.469, 0.122, 0.102, metal[0]);
      display(name, 0.5, 0.411, 0.22, 0.686, true);
      caps(kind, 0.5, 0.68, 0.083, 0.62, metal[0], 0.24);
    } else if (style === "drop") {
      // Use the illustrated portion of a supplied card, preserving its aspect.
      const face = media.faces[index];
      rect(0, 0, 1, 1, "#f4efdf");
      if (face) {
        const width = face.width * 0.84;
        const height = width * 0.52 / (aspect * 0.912);
        g.drawImage(face, 0.08 * face.width, 0.137 * face.height, width, height,
          0.044 * W, 0.032 * H, 0.912 * W, 0.52 * H);
      } else {
        cover(index % 2 ? alt : pic, 0.044, 0.032, 0.912, 0.52, 0.15 + index * 0.17);
      }
      border(0.027, 0.019, 0.946, 0.962);
      const x = index < 2 ? 0.184 : index > 2 ? 0.816 : 0.5;
      rect(x - 0.094, 0, 0.188, 0.116, dark);
      caps(String(index + 1).padStart(2, "0"), x, 0.059, 0.043, 0.146, metal[0]);
      mark(0.5, 0.625, 0.158, dark);
      words(name, 0.5, 0.776, 0.055, 0.811, "Caps", dark, 0.005, false, false, 3);
      caps(skin.setCode, 0.5, 0.921, 0.024, 0.49, dark);
    } else if (style === "tournament") {
      // A silver, double-struck frame around the illustration and set masthead.
      cover(pic, 0, 0, 1, 0.854, 0.5, 0.33);
      edge(0.49);
      coat([[0, 0.98], [0.12, 0.2], [0.41, 0], [0.6, 0.21], [0.78, 1], [1, 1]]);
      border(0.032, 0.027, 0.936, 0.946);
      border(0.043, 0.034, 0.914, 0.932);
      crest(0.5, 0.594, 0.16, 0.826);
      display(name, 0.5, 0.717, 0.083, 0.826, true);
      rect(0.045, 0.817, 0.91, 0.091, blend(dark, tone, dark));
      rule(0.5, 0.817, 0.91);
      rule(0.5, 0.908, 0.91);
      caps(kind, 0.5, 0.863, 0.042, 0.842, paper, 0.096);
      caps(media.count, 0.5, 0.939, 0.026, 0.65, metal[0]);
    } else if (style === "rules") {
      rect(0, 0, 1, 1, "#f4ecda");
      rect(0, 0, 1, 0.162, blend(dark, tone, dark));
      mark(0.122, 0.082, 0.155);
      display(name, 0.587, 0.056, 0.043, 0.703);
      caps("Rules insert", 0.587, 0.119, 0.021, 0.68, metal[0]);
      cover(alt, 0.059, 0.204, 0.882, 0.46);
      caps(kind, 0.5, 0.769, 0.032, 0.8, dark);
      caps(media.count, 0.5, 0.847, 0.026, 0.65, dark);
    } else if (style === "leaves") {
      rect(0, 0, 1, 1, "#ede7d4");
      for (let j = 1; j < 75; j++) {
        const line = j % 5 ? "#c2bbac" : "#aca597";
        if (index) rect(0, j / 75, 1, 0.0035, line);
        else rect(j / 75, 0, 0.0035, 1, line);
      }
    } else if (style === "modern" || style === "enamel" || style === "retail") {
      const inset = style === "enamel";
      const inner = style === "retail";
      // Shift the crop and tint for each display facing without inventing deck names.
      cover(index % 2 ? alt : pic, 0, 0, 1, 1, inner ? 0.22 + (index % 3) * 0.28 : 0.5, 0.32);
      edge(inset ? 0.66 : 0.41);
      coat([[0, 0.36], [0.26, 0], [0.49, 0.02], [0.76, 0.88], [1, 1]]);
      if (inner) {
        const accent = ["#328998", "#8a3f32", "#65448d"][index % 3]!;
        rect(0, 0.72, 1, 0.28, blend(dark, accent, dark));
        rule(0.5, 0.72, 1);
        mark(0.5, 0.17, 0.21);
        display(edition?.sku.decks[index] ?? name, 0.5, 0.612, 0.087, 0.9, true);
      } else {
        const named = !inset && deckName.toLowerCase() !== name.toLowerCase() &&
          deckName.toLowerCase() !== kind.toLowerCase();
        crest(0.5, 0.59, 0.17, 0.81);
        display(name, 0.5, named ? 0.715 : 0.746, 0.086, 0.875, true);
        if (named) caps(deckName, 0.5, 0.833, 0.035, 0.85, paper, 0.075);
        if (inset) {
          rule(0.5, 0.852, 0.63);
          caps(kind, 0.5, 0.9, 0.032, 0.76);
        } else band(kind, 0.885);
      }
    } else if (style === "panorama" || style === "fascia") {
      const narrow = style === "fascia";
      cover(narrow ? alt : pic, 0, 0, 1, 1, 0.54, 0.35);
      edge(0.44);
      rect(0, 0, 1, 1, grad(0, 0, 1, 0, [
        [0, dark + "eb"], [0.38, dark + "a8"], [0.76, dark + "15"], [1, dark + "55"],
      ]));
      if (narrow) {
        mark(0.102, 0.5, Math.min(0.105, 0.64 / aspect));
        display(name, 0.45, 0.5, 0.31, 0.54, true);
        rect(0.75, 0, 0.25, 1, dark + "cc");
        caps(kind, 0.875, 0.5, 0.137, 0.21, paper, 0.07);
      } else {
        mark(0.304, 0.243, 0.225 / aspect);
        display(name, 0.304, 0.541, 0.155, 0.52, true);
        rule(0.304, 0.759, 0.41);
        caps(kind, 0.304, 0.841, 0.052, 0.48);
      }
    } else if (style === "rail") {
      rect(0, 0, 1, 1, blend(dark, tone, dark));
      rule(0.5, 0.075, 0.98);
      mark(0.086, 0.5, 0.61 / aspect);
      caps(kind, 0.5, 0.5, 0.25, 0.65);
      caps(skin.setCode, 0.915, 0.5, 0.19, 0.105, metal[0]);
    } else if (style === "hanger") {
      cover(alt);
      coat([[0, 0.85], [0.17, 0.49], [0.27, 0.72], [1, 1]]);
      mark(0.101, 0.096, 0.097);
      display(name, 0.5, 0.127, 0.058, 0.64, true, 1);
      caps(skin.setCode, 0.9, 0.097, 0.031, 0.14, metal[0]);
    } else if (style === "blister") {
      cover(pic);
      edge(0.77);
      band(kind, 0.872);
    } else if (style === "storage" || style === "inside") {
      if (style === "inside") {
        border(0.055, 0.047, 0.89, 0.906);
        mark(0.5, 0.46, 0.47);
        caps(skin.setCode, 0.5, 0.76, 0.042, 0.63, metal[0]);
      } else {
        // The skirt covers the upper half of the base when the lid is seated.
        rule(0.5, 0.657, 0.9);
        caps(skin.setCode, 0.5, 0.813, 0.092, 0.43, metal[0]);
      }
    } else if (style === "card") {
      const face = media.faces[index % media.faces.length];
      if (face) g.drawImage(face, 0, 0, W, H);
      else mark(0.5, 0.5, 0.38);
    } else if (style === "tape") {
      rect(0, 0, 1, 1, "#f1ede2");
      caps("Sealed at factory", 0.5, 0.36, 0.25, 0.9, "#a4211d", 0.025);
      caps("Check seal on arrival", 0.5, 0.68, 0.2, 0.9, "#a4211d", 0.025);
    } else if (style === "header") {
      rect(
        0,
        0,
        1,
        1,
        i === 7 ? blend("#de5522", "#131319", "#131319") : "#10131a",
      );
      caps("13+", 0.9, 0.67, 0.14, 0.14);
      caps(
        i === 8 ? qty + " decks" : "Includes",
        i === 8 ? 0.5 : 0.155,
        0.42,
        0.14,
        0.23,
      );
      caps(
        i === 8
          ? "Ready to play"
          : i === 1
            ? media.count
            : qty + " " + packType,
        i === 8 ? 0.5 : 0.155,
        0.637,
        0.13,
        i === 8 ? 0.5 : 0.25,
      );
    } else if (style === "side") {
      if (i === 1) {
        rect(
          0,
          0,
          1,
          1,
          theme === "Blue"
            ? blend("#718ca9", "#d9edf5", "#849eb6")
            : blend("#cfc6b5", "#f6f0e1", "#d3cab9"),
        );
        turn(() => caps(name, 0.5, 0.5, 0.27, 0.72, dark));
      } else if (i === 9) rect(0, 0, 1, 1, "#ece9dc");
      else {
        mark(
          0.5,
          i === 13 ? 0.096 : 0.132,
          Math.min(0.53, (i === 13 ? 0.102 : 0.146) / aspect),
        );
        turn(() =>
          display(
            i === 6 ? deckName : i === 4 ? "Collector Boosters" : name,
            0.485,
            0.5,
            Math.min(0.31, 0.125 / aspect),
            0.485,
            true,
          ),
        );
        rule(0.5, 0.805, 0.57, 0.63);
        caps(
          skin.setCode,
          0.5,
          0.854,
          Math.min(0.03, 0.18 * aspect),
          0.7,
          metal[0],
        );
        const line: number | undefined = [, , 0.887, , , , 0.907, 0.914, 0.871][
          i
        ];
        if (line) {
          rect(0, line, 1, 1 - line, dark);
          rule(0.5, line, 1);
        }
      }
    } else if (style === "spine") {
      const h = Math.min(0.386, 1 / aspect);
      mark(0.155, 0.5, 0.493 * h);
      display(name, 0.594, 0.5, 0.34, 0.647);
    } else if (style === "back") {
      cover(alt, 0, 0, 1, 0.59);
      edge(0.68);
      coat([
        [0, 0.05],
        [0.27, 0.02],
        [0.56, 1],
        [1, 1],
      ]);
      crest(0.5, 0.526, Math.min(0.145, 0.13 / aspect));
      display(i === 6 ? deckName : name, 0.5, 0.645, 0.088, 0.825, true);
      caps(kind, 0.5, 0.744, 0.033, 0.79, metal[0]);
      if (edition) words(edition.credit, 0.5, 0.822, 0.04, 0.855, "Italic");
      if (edition)
        caps("Art by " + edition.artist, 0.5, 0.875, 0.022, 0.825, paper, 0.09);
      rule(0.5, 0.921, 0.845, 0.7);
      caps(skin.setCode + "   /   EN", 0.5, 0.96, 0.021, 0.45, metal[0]);
    } else if (style === "case") {
      border(0.044, 0.029, 0.912, 0.942);
      mark(0.5, 0.49, 0.445);
      caps(deckName, 0.5, 0.082, 0.03, 0.795, metal[0]);
      rule(0.5, 0.918, 0.64);
    } else if (i === 6) {
      cover(pic, 0, 0.024, 1, 0.7, 0.47, 0.27);
      edge(0.96);
      coat([
        [0, 1],
        [0.075, 0.65],
        [0.24, 0.02],
        [0.41, 0.01],
        [0.565, 0.26],
        [0.697, 0.97],
        [0.746, 1],
        [1, 1],
      ]);
      rect(
        0,
        0.731,
        1,
        0.18,
        grad(0, 0.731, 0, 0.91, [
          [0, dark],
          [1, "#021115"],
        ]),
      );
      words(name, 0.5, 0.086, 0.072, 0.82, "Caps", paper, 0.016, true, true, 2);
      crest(0.5, 0.623, 0.198, 0.823);
      display(deckName, 0.5, 0.745, 0.078, 0.88, false, 2);
      caps(
        media.count +
          (sku.hasSampler ? "   •   " + packType + " sample pack" : ""),
        0.5,
        0.849,
        0.02,
        0.826,
        metal[0],
        0.078,
      );
      band(kind, 0.907);
    } else if (style === "tray" || style === "cap") {
      if (style === "tray") {
        crest(0.5, 0.33, Math.min(0.18, 0.33 / aspect));
        display(name, 0.5, 0.646, 0.25, 0.768, true);
      } else {
        rule(0.5, 0.075, 0.97, 0.67);
        rule(0.5, 0.925, 0.97, 0.67);
        display(name, 0.5, 0.48, 0.43, 0.7, true);
      }
    } else if (style === "lid") {
      cover(pic);
      edge(0.9);
      coat([
        [0, 0.2],
        [0.29, 0.06],
        [0.72, 0.87],
        [1, 1],
      ]);
      crest(0.5, 0.544, 0.192, 0.808);
      display(name, 0.5, 0.786, 0.16, 0.79, true);
      caps(kind, 0.5, 0.925, 0.045, 0.83);
    } else if (style === "art") {
      if (i === 3 && aspect < 0.19) {
        rect(0, 0, 1, 1, dark);
        turn(() => display(name, 0.5, 0.5, 0.6, 0.69, true));
      } else if (i === 4) {
        cover(alt, 0, 0, 1, 1, 0.5, 0.04);
        edge(0.75);
        coat([
          [0, 0.3],
          [0.43, 0],
          [1, 0.82],
        ]);
        if (index === 0)
          coat([
            [0, 0],
            [0.5, 0.07],
            [1, 0.89],
          ]);
      } else {
        cover(index % 2 ? alt : pic);
        edge(0.46);
      }
    } else if (style === "deck") {
      const title = edition?.names[index]?.split(",")[0] ?? name;
      border(0.048, 0.039, 0.904, 0.922);
      mark(0.5, 0.458, 0.474);
      display(title, 0.5, 0.793, 0.093, 0.81);
    } else if (style === "paper") {
      rect(0, 0, 1, 1, "#fbf9f1");
      for (const a of [0.147, 0.853])
        for (let y = 0.01; y < 0.985; y += 0.047) {
          g.strokeStyle = "#aba599";
          g.lineWidth = W * 0.0016;
          g.beginPath();
          g.moveTo(a * W, y * H);
          g.lineTo(a * W, (y + 0.031) * H);
          g.lineTo((a + (a < 0.5 ? -0.013 : 0.013)) * W, (y + 0.042) * H);
          g.stroke();
        }
      const sl = secretLairPaperGeometry(aspect);
      mark(0.5, sl.markY, sl.markW);
      words(
        name,
        0.5,
        sl.titleY,
        0.066,
        0.66,
        "Caps",
        dark,
        0.005,
        false,
        false,
        3,
      );
      caps(kind || "Drop Series", 0.5, sl.subtitleY, 0.025, 0.58, dark, 0.24);
      caps(skin.setCode, 0.5, 0.929, 0.015, 0.26, dark);
    } else if (style === "label") {
      rect(0, 0, 1, 1, "#f5f0e4");
      mark(0.178, 0.16, 0.207, dark);
      caps(skin.setCode + "   /   EN", 0.61, 0.12, 0.088, 0.57, dark, 0.06);
      caps(media.contents, 0.61, 0.217, 0.052, 0.56, dark);
      for (const y of [0.305, 0.629]) {
        for (let j = 0; j < 118; j++)
          if (j % 3 === 0 || Math.sin(j * 61.31) > 0.04)
            rect(0.074 + j * 0.0072, y, 0.0073, 0.191, dark);
        caps(
          y < 0.4 ? packType + " Display" : name,
          0.5,
          y + 0.253,
          0.05,
          0.864,
          dark,
          0.06,
        );
      }
    } else if (style === "scene") {
      cover(pic, 0, 0, 1, 0.8, 0.42, 0.19);
      edge(0.63);
      coat([
        [0, 0.48],
        [0.2, 0],
        [0.392, 0.04],
        [0.63, 0.83],
        [0.795, 1],
        [1, 0.95],
      ]);
      crest(0.5, 0.544, 0.19, 0.76);
      display(name, 0.5, 0.709, 0.107, 0.874, true);
      words(deckName, 0.5, 0.819, 0.064, 0.81, "Italic");
      band(media.contents, 0.904);
    } else if (style === "tome" || style === "anthology") {
      const warm = style === "tome";
      const x = warm ? 0.5 : 0.673,
        y = warm ? 0.424 : 0.5;
      cover(pic);
      rect(0, 0, 1, 1, dark + (warm ? "83" : "d9"));
      const v = g.createRadialGradient(
        x * W,
        y * H,
        0,
        x * W,
        y * H,
        W * (warm ? 0.68 : 0.46),
      );
      v.addColorStop(0, warm ? "#ef7419be" : "#4df7df78");
      v.addColorStop(0.51, warm ? "#9327147b" : "#01525631");
      v.addColorStop(1, dark + "e6");
      rect(0, 0, 1, 1, v);
      border(0.032, 0.03, 0.936, 0.94);
      for (let n of warm
        ? [0.243, 0.275, 0.356, 0.363]
        : [0.171, 0.188, 0.253]) {
        g.save();
        g.globalAlpha = 0.73;
        g.strokeStyle = foil(x, y, 2 * n, 2 * n * aspect);
        g.lineWidth = 0.002 * W;
        g.beginPath();
        g.arc(x * W, y * H, n * W, 0, 2 * Math.PI);
        g.stroke();
        g.restore();
      }
      mark(x, y, warm ? 0.324 : 0.23);
      if (warm) {
        caps(kind || "Signature Spellbook", 0.5, 0.758, 0.032, 0.827);
        display(name, 0.5, 0.854, 0.121, 0.74, true, 2);
      } else {
        const vault = vaultPanelCopy(name, kind, sku.setName);
        caps(vault.eyebrow, 0.231, 0.397, 0.042, 0.307);
        display(vault.heading, 0.23, 0.5, 0.101, 0.34, true, 2);
        if (vault.subtitle) {
          words(vault.subtitle, 0.232, 0.605, 0.052, 0.268, "Italic");
        }
      }
    } else if (style === "antique") {
      rect(0, 0, 1, 1, "#381d19");
      rect(0.044, 0.033, 0.912, 0.934, blend("#85502e", "#edd498", "#85502e"));
      rect(0.061, 0.045, 0.878, 0.91, "#56261d");
      g.save();
      g.beginPath();
      g.ellipse(0.5 * W, 0.483 * H, 0.4 * W, 0.405 * H, 0, 0, 2 * Math.PI);
      g.clip();
      cover(pic, 0, 0.077, 1, 0.814);
      coat([
        [0, 0.78],
        [0.26, 0.024],
        [0.43, 0.09],
        [0.69, 0.93],
        [1, 1],
      ]);
      g.strokeStyle = metal[0];
      g.lineWidth = 0.006 * W;
      g.stroke();
      g.restore();
      mark(0.5, 0.456, 0.202);
      const antique = splitAntiqueTitle(name, deckName);
      display(antique.primary, 0.5, antique.secondary ? 0.648 : 0.684, 0.092, 0.716, true, 2);
      if (antique.secondary) {
        caps(
          antique.secondary,
          0.5,
          0.768,
          0.026,
          0.62,
          metal[0],
          0.22,
        );
      }
      caps(kind || "Starter Deck", 0.5, 0.92, 0.028, 0.702);
    } else if (style === "night") {
      cover(pic);
      edge(0.72);
      coat([
        [0, 0.37],
        [0.33, 0],
        [0.49, 0.39],
        [0.64, 0.86],
        [0.86, 1],
        [1, 1],
      ]);
      crest(0.5, 0.543, 0.166, 0.585);
      display(name, 0.5, 0.688, 0.107, 0.745, true);
      caps(
        sku.setName.split(":")[1]?.trim() ?? kind,
        0.5,
        0.772,
        0.03,
        0.53,
        paper,
        0.17,
      );
      rule(0.5, 0.809, 0.57);
      caps(
        qty + " decks   •   Ready to play",
        0.5,
        0.852,
        0.022,
        0.504,
        metal[0],
      );
    } else if (i === 7 || i === 8) {
      if (i === 7) {
        cover(pic, 0, 0.036, 1, 0.937, 0.205, 0.5);
        edge(0.54);
        coat([
          [0, 1],
          [0.075, 0.59],
          [0.24, 0],
          [0.68, 0.13],
          [0.849, 0.92],
          [1, 1],
        ]);
        mark(0.154, 0.119, 0.165);
        display(name, 0.575, 0.117, 0.064, 0.616, true);
        display(deckName.split(",")[0]!, 0.5, 0.861, 0.079, 0.628);
        band("Planeswalker Deck", 0.914);
      } else {
        cover(pic, 0, 0.133, 1, 0.842, 0.5, 0.25);
        edge(0.72);
        coat([
          [0, 1],
          [0.136, 0.91],
          [0.26, 0.29],
          [0.485, 0],
          [0.651, 0.27],
          [0.76, 0.73],
          [0.86, 0.83],
          [1, 1],
        ]);
        display(name, 0.5, 0.107, 0.112, 0.615, true);
        mark(0.5, 0.739, 0.138);
        band("Starter Kit", 0.871);
      }
    } else if (i === 1) {
      cover(pic);
      edge(0.75);
      coat([
        [0, 0.53],
        [0.29, 0.05],
        [0.49, 0.03],
        [0.79, 0.97],
        [1, 1],
      ]);
      crest(0.5, 0.663, 0.162, 0.619);
      display(name, 0.5, 0.8, 0.085, 0.67, true);
      caps(kind, 0.5, 0.899, 0.029, 0.689);
      caps(media.count, 0.5, 0.955, 0.022, 0.516, metal[0]);
    } else if (style === "bundlelip") {
      display(name, 0.46, 0.536, 0.372, 0.75, true);
      rule(0.46, 0.877, 0.72, 0.52);
      rect(0.917, 0, 0.083, 1, dark);
      rect(0.917, 0, 0.002, 1, metal[3]);
    } else if (i === 5) {
      cover(pic, 0, 0, 1, 0.777, 0.5, 0.4);
      edge(0.57);
      coat([
        [0, 0.47],
        [0.29, 0],
        [0.422, 0.062],
        [0.665, 0.89],
        [1, 1],
      ]);
      const dusk = g.createRadialGradient(
        0.113 * W,
        0.22 * H,
        0.04 * W,
        0.113 * W,
        0.22 * H,
        0.291 * W,
      );
      dusk.addColorStop(0, dark + "ce");
      dusk.addColorStop(1, dark + "00");
      rect(0, 0, 1, 1, dusk);
      mark(0.139, 0.187, 0.137);
      words(
        media.contents.toUpperCase(),
        0.14,
        0.334,
        0.024,
        0.223,
        "Label",
        paper,
        0.07,
      );
      ribbon(kind || "Bundle", 0.663);
    } else if (i === 2) {
      cover(pic);
      edge(0.7);
      coat([
        [0, 0.29],
        [0.39, 0.02],
        [0.555, 0.38],
        [0.81, 0.93],
        [1, 1],
      ]);
      crest(0.5, 0.574, 0.207, 0.8);
      display(name, 0.5, 0.777, 0.126, 0.857, true);
      band(kind || "Prerelease", 0.887);
    } else if (style === "collector") {
      cover(pic);
      edge(0.75);
      coat([
        [0, 0.2],
        [0.36, 0],
        [0.636, 0.52],
        [0.88, 0.94],
        [1, 1],
      ]);
      crest(0.5, 0.65, 0.146, 0.72);
      display(name, 0.5, 0.795, 0.119, 0.817, true);
      band(media.contents, 0.885);
    } else if (style === "banner") {
      cover(pic);
      edge(0.62);
      coat([
        [0, 0.47],
        [0.32, 0],
        [0.537, 0.07],
        [1, 0.86],
      ]);
      mark(0.17, 0.194, 0.121);
    } else if (i === 3) {
      cover(alt);
      edge(0.79);
      coat([
        [0, 0.35],
        [0.57, 0.75],
        [1, 0.95],
      ]);
      mark(0.157, 0.5, 0.157);
      display(name, 0.583, 0.349, 0.304, 0.619, true);
      rule(0.59, 0.612, 0.54, 0.65);
      caps(media.contents, 0.59, 0.769, 0.092, 0.526, paper, 0.18);
    } else {
      throw Error("Missing panel " + i + " / " + style);
    }

    const map = new T.CanvasTexture(c);
    map.flipY = false;
    map.colorSpace = T.SRGBColorSpace;
    map.anisotropy = 8;
    if (marked) {
      const relief = new T.CanvasTexture(negative);
      relief.flipY = false;
      relief.anisotropy = 8;
      pressPlates.set(map, relief);
      textures.add(relief);
    }
    textures.add(map);
    cache.set(key, map);
    return map;
  };
}
