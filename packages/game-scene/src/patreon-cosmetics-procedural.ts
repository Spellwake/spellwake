import * as THREE from "three";

export type PatreonTierSlug =
  | "patreon-01-initiate"
  | "patreon-02-adept"
  | "patreon-03-mage"
  | "patreon-04-archmage"
  | "patreon-05-benefactor";

export type PatreonFxMode = 1 | 5 | 7 | 8;

export type PatreonSleeveMaterialConfig = {
  readonly stockHex: number;
  readonly innerLinerHex: number;
  readonly isMatte: boolean;
  readonly coat: number;
  readonly coatRough: number;
  readonly sheen: number;
  readonly sheenColor: number;
  readonly fxMode: PatreonFxMode;
  readonly borderCss: string;
  readonly isHolo: boolean;
};

export const PATREON_SLEEVE_CONFIGS: Readonly<
  Record<PatreonTierSlug, PatreonSleeveMaterialConfig>
> = {
  "patreon-01-initiate": {
    stockHex: 0x171d2c,
    innerLinerHex: 0xd9c6a0,
    isMatte: true,
    coat: 0.1,
    coatRough: 0.34,
    sheen: 0.42,
    sheenColor: 0x3b4868,
    fxMode: 1,
    borderCss: "rgba(217, 183, 120, 0.56)",
    isHolo: false,
  },
  "patreon-02-adept": {
    stockHex: 0x0c202a,
    innerLinerHex: 0x0a1014,
    isMatte: true,
    coat: 0.14,
    coatRough: 0.28,
    sheen: 0.52,
    sheenColor: 0x3c7e92,
    fxMode: 5,
    borderCss: "rgba(207, 224, 236, 0.62)",
    isHolo: false,
  },
  "patreon-03-mage": {
    stockHex: 0x0c1429,
    innerLinerHex: 0x141e38,
    isMatte: false,
    coat: 0.84,
    coatRough: 0.08,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 8,
    borderCss: "rgba(228, 190, 112, 0.68)",
    isHolo: true,
  },
  "patreon-04-archmage": {
    stockHex: 0x110c20,
    innerLinerHex: 0x1c1433,
    isMatte: true,
    coat: 0.16,
    coatRough: 0.26,
    sheen: 0.65,
    sheenColor: 0x5c3696,
    fxMode: 8,
    borderCss: "rgba(218, 224, 244, 0.68)",
    isHolo: true,
  },
  "patreon-05-benefactor": {
    stockHex: 0x18050b,
    innerLinerHex: 0xd6b676,
    isMatte: true,
    coat: 0.12,
    coatRough: 0.32,
    sheen: 0.88,
    sheenColor: 0x6b132b,
    fxMode: 7,
    borderCss: "rgba(248, 214, 122, 0.78)",
    isHolo: false,
  },
};

export function isPatreonTierSlug(
  value: string | null | undefined,
): value is PatreonTierSlug {
  return (
    value === "patreon-01-initiate" ||
    value === "patreon-02-adept" ||
    value === "patreon-03-mage" ||
    value === "patreon-04-archmage" ||
    value === "patreon-05-benefactor"
  );
}

function drawPolygonStar(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  points: number,
  outerR: number,
  innerR: number,
  rotation = -Math.PI / 2,
): void {
  ctx.beginPath();
  for (let i = 0; i < points * 2; i += 1) {
    const r = i % 2 === 0 ? outerR : innerR;
    const a = rotation + (i * Math.PI) / points;
    const x = cx + Math.cos(a) * r;
    const y = cy + Math.sin(a) * r;
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.closePath();
}

function drawSovereignCrown(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  scale: number,
): void {
  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(scale, scale);
  ctx.beginPath();
  ctx.moveTo(-46, 22);
  ctx.lineTo(-54, -14);
  ctx.lineTo(-26, 2);
  ctx.lineTo(-14, -30);
  ctx.lineTo(0, -6);
  ctx.lineTo(14, -30);
  ctx.lineTo(26, 2);
  ctx.lineTo(54, -14);
  ctx.lineTo(46, 22);
  ctx.closePath();
  ctx.fill();
  ctx.stroke();
  ctx.beginPath();
  ctx.roundRect(-48, 24, 96, 10, 4);
  ctx.fill();
  ctx.stroke();
  ctx.restore();
}

function drawCornerFiligree(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  inset: number,
  len: number,
): void {
  const corners: readonly [number, number, number, number][] = [
    [inset, inset, 1, 1],
    [w - inset, inset, -1, 1],
    [inset, h - inset, 1, -1],
    [w - inset, h - inset, -1, -1],
  ];
  for (const [x, y, sx, sy] of corners) {
    ctx.beginPath();
    ctx.moveTo(x, y + sy * len);
    ctx.lineTo(x, y);
    ctx.lineTo(x + sx * len, y);
    ctx.stroke();

    ctx.beginPath();
    ctx.moveTo(x + sx * (len * 0.28), y + sy * (len * 0.28));
    ctx.lineTo(x + sx * (len * 0.62), y + sy * (len * 0.28));
    ctx.moveTo(x + sx * (len * 0.28), y + sy * (len * 0.28));
    ctx.lineTo(x + sx * (len * 0.28), y + sy * (len * 0.62));
    ctx.stroke();
  }
}

function drawInitiateArtwork(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  isBack: boolean,
  asMask: boolean,
): void {
  const cx = w * 0.5;
  const cy = h * 0.5;
  const u = Math.min(w, h);

  if (asMask) {
    ctx.fillStyle = "#080808";
    ctx.fillRect(0, 0, w, h);
  } else {
    const bg = ctx.createRadialGradient(cx, cy * 0.88, u * 0.06, cx, cy, h * 0.72);
    bg.addColorStop(0, isBack ? "#252e44" : "#22293b");
    bg.addColorStop(0.62, "#171d2c");
    bg.addColorStop(1, "#0d111b");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);
  }

  const brass = asMask ? "#e2e2e2" : "#c8a363";
  const ivory = asMask ? "#b4b4b4" : "#dfd3bd";
  const spark = asMask ? "#ffffff" : "#f4b252";

  ctx.save();
  ctx.strokeStyle = brass;
  ctx.lineWidth = Math.max(1.5, u * 0.008);
  ctx.strokeRect(w * 0.065, h * 0.05, w * 0.87, h * 0.9);
  ctx.strokeStyle = ivory;
  ctx.globalAlpha = asMask ? 0.6 : 0.42;
  ctx.lineWidth = Math.max(1, u * 0.004);
  ctx.strokeRect(w * 0.09, h * 0.07, w * 0.82, h * 0.86);
  ctx.globalAlpha = 1;
  ctx.strokeStyle = brass;
  ctx.lineWidth = Math.max(1.4, u * 0.007);
  drawCornerFiligree(ctx, w, h, w * 0.09, u * 0.11);

  // Concentric apprentice compass & astrolabe rings
  for (const frac of [0.34, 0.28, 0.19]) {
    ctx.beginPath();
    ctx.arc(cx, cy, u * frac, 0, Math.PI * 2);
    ctx.strokeStyle = frac === 0.28 ? ivory : brass;
    ctx.lineWidth = Math.max(1, u * (frac === 0.34 ? 0.007 : 0.0045));
    ctx.stroke();
  }

  // Degree ticks around outer compass
  for (let i = 0; i < 36; i += 1) {
    const a = (i * Math.PI * 2) / 36;
    const r0 = u * (i % 3 === 0 ? 0.31 : 0.325);
    const r1 = u * 0.34;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0);
    ctx.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1);
    ctx.strokeStyle = brass;
    ctx.lineWidth = Math.max(1, u * 0.004);
    ctx.stroke();
  }

  // Compass rose needles
  drawPolygonStar(ctx, cx, cy, 4, u * 0.29, u * 0.048, -Math.PI / 2);
  ctx.fillStyle = brass;
  ctx.fill();
  drawPolygonStar(ctx, cx, cy, 4, u * 0.18, u * 0.036, -Math.PI / 4);
  ctx.fillStyle = ivory;
  ctx.fill();

  if (isBack) {
    // Waxing & waning lunar crescents at top and bottom of grimoire back
    for (const dir of [-1, 1]) {
      const ly = cy + dir * h * 0.3;
      ctx.beginPath();
      ctx.arc(cx, ly, u * 0.055, 0, Math.PI * 2);
      ctx.strokeStyle = brass;
      ctx.lineWidth = Math.max(1.2, u * 0.006);
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(cx + u * 0.015, ly, u * 0.04, 0, Math.PI * 2);
      ctx.fillStyle = asMask ? "#080808" : "#171d2c";
      ctx.fill();
    }
  }

  // Central amber first-spark diamond
  if (!asMask) {
    const glow = ctx.createRadialGradient(cx, cy, 0, cx, cy, u * 0.13);
    glow.addColorStop(0, "rgba(255, 207, 118, 0.72)");
    glow.addColorStop(0.55, "rgba(232, 156, 66, 0.22)");
    glow.addColorStop(1, "rgba(232, 156, 66, 0)");
    ctx.fillStyle = glow;
    ctx.beginPath();
    ctx.arc(cx, cy, u * 0.13, 0, Math.PI * 2);
    ctx.fill();
  }
  drawPolygonStar(ctx, cx, cy, 4, u * 0.075, u * 0.034, -Math.PI / 2);
  ctx.fillStyle = spark;
  ctx.fill();
  ctx.restore();
}

function drawAdeptArtwork(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  isBack: boolean,
  asMask: boolean,
): void {
  const cx = w * 0.5;
  const cy = h * 0.5;
  const u = Math.min(w, h);

  if (asMask) {
    ctx.fillStyle = "#080808";
    ctx.fillRect(0, 0, w, h);
  } else {
    const bg = ctx.createRadialGradient(cx, cy * 0.9, u * 0.05, cx, cy, h * 0.75);
    bg.addColorStop(0, "#193c4a");
    bg.addColorStop(0.58, "#0e2430");
    bg.addColorStop(1, "#071218");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);
  }

  const silver = asMask ? "#e8e8e8" : "#dce5ec";
  const cyan = asMask ? "#c8c8c8" : "#8ed8dc";

  ctx.save();
  ctx.strokeStyle = silver;
  ctx.lineWidth = Math.max(1.5, u * 0.008);
  ctx.strokeRect(w * 0.06, h * 0.048, w * 0.88, h * 0.904);
  drawCornerFiligree(ctx, w, h, w * 0.088, u * 0.12);

  // Concentric rune circles
  for (const frac of [0.36, 0.3, 0.22, 0.14]) {
    ctx.beginPath();
    ctx.arc(cx, cy, u * frac, 0, Math.PI * 2);
    ctx.strokeStyle = frac === 0.22 ? cyan : silver;
    ctx.lineWidth = Math.max(1, u * (frac === 0.36 ? 0.007 : 0.0045));
    ctx.stroke();
  }

  // 16 etched geometric rune glyphs around the ring
  ctx.strokeStyle = silver;
  ctx.lineWidth = Math.max(1.1, u * 0.0048);
  for (let i = 0; i < 16; i += 1) {
    const a = (i * Math.PI * 2) / 16;
    const rx = cx + Math.cos(a) * u * 0.33;
    const ry = cy + Math.sin(a) * u * 0.33;
    ctx.save();
    ctx.translate(rx, ry);
    ctx.rotate(a + Math.PI / 2);
    ctx.beginPath();
    ctx.moveTo(0, -u * 0.018);
    ctx.lineTo(0, u * 0.018);
    ctx.moveTo(-u * 0.012, -u * 0.006);
    ctx.lineTo(u * 0.012, u * 0.008);
    ctx.stroke();
    ctx.restore();
  }

  // Vertical lunation arcs
  for (const dir of [-1, 1]) {
    ctx.beginPath();
    ctx.arc(cx, cy + dir * h * 0.25, u * 0.16, 0, Math.PI * 2);
    ctx.strokeStyle = cyan;
    ctx.globalAlpha = asMask ? 0.65 : 0.48;
    ctx.lineWidth = Math.max(1, u * 0.004);
    ctx.stroke();
  }
  ctx.globalAlpha = 1;

  // Central Moonstone cabochon crystal
  if (!asMask) {
    const moon = ctx.createRadialGradient(
      cx - u * 0.03,
      cy - u * 0.03,
      u * 0.01,
      cx,
      cy,
      u * (isBack ? 0.13 : 0.11),
    );
    moon.addColorStop(0, "#e6f8ff");
    moon.addColorStop(0.38, "#6ac5f0");
    moon.addColorStop(0.75, "#1f6a96");
    moon.addColorStop(1, "#0b2434");
    ctx.fillStyle = moon;
  } else {
    ctx.fillStyle = "#ffffff";
  }
  drawPolygonStar(ctx, cx, cy, 6, u * (isBack ? 0.125 : 0.105), u * 0.072);
  ctx.fill();
  ctx.strokeStyle = silver;
  ctx.lineWidth = Math.max(1.5, u * 0.007);
  ctx.stroke();
  ctx.restore();
}

function drawMageArtwork(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  isBack: boolean,
  asMask: boolean,
): void {
  const cx = w * 0.5;
  const cy = h * 0.5;
  const u = Math.min(w, h);

  if (asMask) {
    ctx.fillStyle = "#080808";
    ctx.fillRect(0, 0, w, h);
  } else {
    const bg = ctx.createRadialGradient(cx, cy, u * 0.06, cx, cy, h * 0.72);
    bg.addColorStop(0, "#1c2d5c");
    bg.addColorStop(0.55, "#101a38");
    bg.addColorStop(1, "#070b1a");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);
  }

  const brass = asMask ? "#f0f0f0" : "#e4be70";
  const storm = asMask ? "#d8d8d8" : "#7ad2ff";

  ctx.save();
  ctx.strokeStyle = brass;
  ctx.lineWidth = Math.max(1.8, u * 0.009);
  ctx.strokeRect(w * 0.06, h * 0.048, w * 0.88, h * 0.904);
  drawCornerFiligree(ctx, w, h, w * 0.09, u * 0.125);

  // Arcane hexagonal spell-circle geometry
  ctx.strokeStyle = brass;
  ctx.lineWidth = Math.max(1.4, u * 0.0065);
  ctx.beginPath();
  ctx.arc(cx, cy, u * 0.35, 0, Math.PI * 2);
  ctx.stroke();
  ctx.beginPath();
  ctx.arc(cx, cy, u * 0.27, 0, Math.PI * 2);
  ctx.stroke();

  for (const rot of [0, Math.PI / 6]) {
    ctx.beginPath();
    for (let i = 0; i < 6; i += 1) {
      const a = rot + (i * Math.PI) / 3;
      const x = cx + Math.cos(a) * u * 0.34;
      const y = cy + Math.sin(a) * u * 0.34;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.closePath();
    ctx.strokeStyle = rot === 0 ? brass : storm;
    ctx.lineWidth = Math.max(1.2, u * 0.0055);
    ctx.stroke();
  }

  // Stormglass lightning filigree veins
  ctx.strokeStyle = storm;
  ctx.lineWidth = Math.max(1.2, u * 0.005);
  for (let i = 0; i < 8; i += 1) {
    const a = (i * Math.PI) / 4 + Math.PI / 8;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(a) * u * 0.12, cy + Math.sin(a) * u * 0.12);
    ctx.lineTo(
      cx + Math.cos(a + 0.12) * u * 0.22,
      cy + Math.sin(a + 0.12) * u * 0.22,
    );
    ctx.lineTo(cx + Math.cos(a) * u * 0.33, cy + Math.sin(a) * u * 0.33);
    ctx.stroke();
  }

  // Central stormglass oval diffraction medallion
  ctx.beginPath();
  ctx.ellipse(
    cx,
    cy,
    u * (isBack ? 0.15 : 0.13),
    u * (isBack ? 0.22 : 0.18),
    0,
    0,
    Math.PI * 2,
  );
  if (asMask) {
    ctx.fillStyle = "#ffffff";
  } else {
    const core = ctx.createLinearGradient(cx - u * 0.15, cy - u * 0.2, cx + u * 0.15, cy + u * 0.2);
    core.addColorStop(0, "#7ad2ff");
    core.addColorStop(0.5, "#9c72ff");
    core.addColorStop(1, "#e4be70");
    ctx.fillStyle = core;
  }
  ctx.fill();
  ctx.strokeStyle = brass;
  ctx.lineWidth = Math.max(2, u * 0.01);
  ctx.stroke();
  ctx.restore();
}

function drawArchmageArtwork(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  isBack: boolean,
  asMask: boolean,
): void {
  const cx = w * 0.5;
  const cy = h * 0.5;
  const u = Math.min(w, h);

  if (asMask) {
    ctx.fillStyle = "#080808";
    ctx.fillRect(0, 0, w, h);
  } else {
    const bg = ctx.createRadialGradient(cx, cy, u * 0.04, cx, cy, h * 0.74);
    bg.addColorStop(0, "#291c4d");
    bg.addColorStop(0.55, "#150e29");
    bg.addColorStop(1, "#090614");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);
  }

  const platinum = asMask ? "#f0f0f0" : "#e3e7f5";
  const gold = asMask ? "#d8d8d8" : "#ecd08c";

  ctx.save();
  ctx.strokeStyle = platinum;
  ctx.lineWidth = Math.max(1.8, u * 0.0085);
  ctx.strokeRect(w * 0.058, h * 0.046, w * 0.884, h * 0.908);
  ctx.strokeStyle = gold;
  ctx.lineWidth = Math.max(1, u * 0.0045);
  ctx.strokeRect(w * 0.082, h * 0.066, w * 0.836, h * 0.868);
  drawCornerFiligree(ctx, w, h, w * 0.085, u * 0.13);

  // Tilted planetary astrolabe orbits
  for (const [rx, ry, rot, col] of [
    [0.37, 0.37, 0, platinum],
    [0.36, 0.16, Math.PI / 5, gold],
    [0.36, 0.16, -Math.PI / 5, platinum],
    [0.24, 0.24, 0, gold],
  ] as const) {
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(rot);
    ctx.beginPath();
    ctx.ellipse(0, 0, u * rx, u * ry, 0, 0, Math.PI * 2);
    ctx.strokeStyle = col;
    ctx.lineWidth = Math.max(1.2, u * 0.0055);
    ctx.stroke();
    ctx.restore();
  }

  // 8-point astral star compass
  drawPolygonStar(ctx, cx, cy, 8, u * (isBack ? 0.31 : 0.28), u * 0.075, -Math.PI / 2);
  ctx.fillStyle = gold;
  ctx.fill();
  ctx.strokeStyle = platinum;
  ctx.lineWidth = Math.max(1.2, u * 0.005);
  ctx.stroke();

  // Star glints along perimeter
  for (let i = 0; i < 12; i += 1) {
    const a = (i * Math.PI * 2) / 12;
    const sx = cx + Math.cos(a) * u * 0.37;
    const sy = cy + Math.sin(a) * u * 0.37;
    drawPolygonStar(ctx, sx, sy, 4, u * 0.024, u * 0.007, 0);
    ctx.fillStyle = platinum;
    ctx.fill();
  }
  ctx.restore();
}

function drawBenefactorArtwork(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  isBack: boolean,
  asMask: boolean,
): void {
  const cx = w * 0.5;
  const cy = h * 0.5;
  const u = Math.min(w, h);

  if (asMask) {
    ctx.fillStyle = "#080808";
    ctx.fillRect(0, 0, w, h);
  } else {
    const bg = ctx.createRadialGradient(cx, cy, u * 0.04, cx, cy, h * 0.74);
    bg.addColorStop(0, "#380d1b");
    bg.addColorStop(0.54, "#1e060f");
    bg.addColorStop(1, "#0d0206");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);
  }

  const gold = asMask ? "#f8f8f8" : "#f2c96c";
  const champagne = asMask ? "#dcdcdc" : "#ffe7a8";
  const ruby = asMask ? "#404040" : "#9e0214";

  ctx.save();
  // Gilt double border
  ctx.strokeStyle = gold;
  ctx.lineWidth = Math.max(2, u * 0.011);
  ctx.strokeRect(w * 0.056, h * 0.044, w * 0.888, h * 0.912);
  ctx.strokeStyle = champagne;
  ctx.lineWidth = Math.max(1.2, u * 0.005);
  ctx.strokeRect(w * 0.084, h * 0.066, w * 0.832, h * 0.868);
  drawCornerFiligree(ctx, w, h, w * 0.084, u * 0.13);

  // 24-ray radiant solar sunburst
  ctx.strokeStyle = gold;
  for (let i = 0; i < 24; i += 1) {
    const a = (i * Math.PI * 2) / 24;
    const len = i % 2 === 0 ? u * 0.36 : u * 0.25;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(a) * u * 0.11, cy + Math.sin(a) * u * 0.11);
    ctx.lineTo(cx + Math.cos(a) * len, cy + Math.sin(a) * len);
    ctx.lineWidth = Math.max(1.1, u * (i % 2 === 0 ? 0.0065 : 0.0038));
    ctx.stroke();
  }

  // Braided guilloche oval cartouche
  ctx.beginPath();
  ctx.ellipse(cx, cy, u * 0.26, u * 0.34, 0, 0, Math.PI * 2);
  ctx.strokeStyle = gold;
  ctx.lineWidth = Math.max(1.8, u * 0.008);
  ctx.stroke();

  // Sovereign Crown(s)
  ctx.fillStyle = gold;
  ctx.strokeStyle = champagne;
  ctx.lineWidth = Math.max(1, u * 0.004);
  if (isBack) {
    drawSovereignCrown(ctx, cx, cy - h * 0.27, u * 0.0024);
    ctx.save();
    ctx.translate(cx, cy + h * 0.27);
    ctx.scale(1, -1);
    drawSovereignCrown(ctx, 0, 0, u * 0.0024);
    ctx.restore();
  } else {
    drawSovereignCrown(ctx, cx, cy - h * 0.02, u * 0.0036);
  }

  // Pigeon-blood ruby centerpiece diamond + corner studs
  drawPolygonStar(ctx, cx, cy + (isBack ? 0 : h * 0.17), 4, u * 0.11, u * 0.055, -Math.PI / 2);
  ctx.fillStyle = ruby;
  ctx.fill();
  ctx.strokeStyle = champagne;
  ctx.lineWidth = Math.max(1.6, u * 0.0075);
  ctx.stroke();

  if (isBack) {
    for (const [rx, ry] of [
      [w * 0.12, h * 0.1],
      [w * 0.88, h * 0.1],
      [w * 0.12, h * 0.9],
      [w * 0.88, h * 0.9],
    ] as const) {
      ctx.beginPath();
      ctx.arc(rx, ry, u * 0.026, 0, Math.PI * 2);
      ctx.fillStyle = ruby;
      ctx.fill();
      ctx.strokeStyle = gold;
      ctx.lineWidth = Math.max(1.2, u * 0.005);
      ctx.stroke();
    }
  }
  ctx.restore();
}

export function paintPatreonSurface2D(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  tier: PatreonTierSlug,
  surface: "sleeve" | "back",
  asMask = false,
): void {
  const isBack = surface === "back";
  switch (tier) {
    case "patreon-01-initiate":
      drawInitiateArtwork(ctx, width, height, isBack, asMask);
      return;
    case "patreon-02-adept":
      drawAdeptArtwork(ctx, width, height, isBack, asMask);
      return;
    case "patreon-03-mage":
      drawMageArtwork(ctx, width, height, isBack, asMask);
      return;
    case "patreon-04-archmage":
      drawArchmageArtwork(ctx, width, height, isBack, asMask);
      return;
    case "patreon-05-benefactor":
      drawBenefactorArtwork(ctx, width, height, isBack, asMask);
      return;
  }
}

export function createPatreonPbrTextures(
  tier: PatreonTierSlug,
  surface: "sleeve" | "back",
): {
  albedo: THREE.CanvasTexture;
  metallicMask: THREE.CanvasTexture;
  roughnessMask: THREE.CanvasTexture;
} {
  const w = 1024;
  const h = 1434;

  const albedoCanvas = document.createElement("canvas");
  albedoCanvas.width = w;
  albedoCanvas.height = h;
  const actx = albedoCanvas.getContext("2d");
  if (actx) {
    paintPatreonSurface2D(actx, w, h, tier, surface, false);
  }

  const metalCanvas = document.createElement("canvas");
  metalCanvas.width = w;
  metalCanvas.height = h;
  const mctx = metalCanvas.getContext("2d");
  if (mctx) {
    paintPatreonSurface2D(mctx, w, h, tier, surface, true);
  }

  const roughCanvas = document.createElement("canvas");
  roughCanvas.width = w;
  roughCanvas.height = h;
  const rctx = roughCanvas.getContext("2d");
  if (rctx && mctx) {
    const cfg = PATREON_SLEEVE_CONFIGS[tier];
    const baseRough = surface === "back" ? 132 : cfg.isMatte ? 210 : 58;
    const foilRough = 46;
    const src = mctx.getImageData(0, 0, w, h);
    const dst = rctx.createImageData(w, h);
    for (let i = 0; i < src.data.length; i += 4) {
      const m = src.data[i]! / 255;
      const v = Math.round(baseRough * (1 - m) + foilRough * m);
      dst.data[i] = v;
      dst.data[i + 1] = v;
      dst.data[i + 2] = v;
      dst.data[i + 3] = 255;
    }
    rctx.putImageData(dst, 0, 0);
  }

  const albedo = new THREE.CanvasTexture(albedoCanvas);
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = 8;

  const metallicMask = new THREE.CanvasTexture(metalCanvas);
  metallicMask.colorSpace = THREE.NoColorSpace;
  metallicMask.anisotropy = 8;

  const roughnessMask = new THREE.CanvasTexture(roughCanvas);
  roughnessMask.colorSpace = THREE.NoColorSpace;
  roughnessMask.anisotropy = 8;

  return { albedo, metallicMask, roughnessMask };
}
