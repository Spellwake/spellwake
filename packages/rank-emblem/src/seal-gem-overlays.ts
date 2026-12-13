import * as THREE from "three";

/** Smooth domed teardrop cabochon pearl geometry (used for Patreon Adept 12 o'clock moonstone). */
function createTeardropPearlGeometry(
  rx: number,
  ry: number,
  depth: number,
): THREE.BufferGeometry {
  const geo = new THREE.SphereGeometry(1, 24, 18);
  const pos = geo.attributes.position as THREE.BufferAttribute;
  for (let i = 0; i < pos.count; i += 1) {
    const x = pos.getX(i);
    const y = pos.getY(i);
    const z = pos.getZ(i);
    // Taper upper half smoothly toward a graceful teardrop point
    const t = Math.max(0, y);
    const taper = 1 - 0.58 * Math.pow(t, 1.35);
    pos.setXYZ(i, x * rx * taper, y * ry, z * depth * 0.5 * (0.72 + 0.28 * taper));
  }
  geo.computeVertexNormals();
  return geo;
}

export type GemCutKind =
  | "diamond"
  | "round"
  | "hex-round"
  | "octagon"
  | "hexagon"
  | "kite"
  | "teardrop";

export interface SealGemSocketSpec {
  id: string;
  cut: GemCutKind;
  /** World X center (always 0 on symmetrical seals) */
  x: number;
  /** World Y center (Three.js +Y = 12 o'clock, -Y = 6 o'clock) */
  y: number;
  /** World Z girdle plane (Three.js +Z = toward front camera) */
  z: number;
  /** Optional X-axis pitch tilt (radians) to match gently angled 12 o'clock / 6 o'clock bezels */
  rotX?: number;
  /** Horizontal half-width */
  rx: number;
  /** Vertical half-height (for kite, top half-height; use ryBottom for lower point) */
  ry: number;
  /** Optional lower vertical half-height for asymmetric kite cuts */
  ryBottom?: number;
  /** Crown protrusion forward (+Z) above girdle */
  crownH: number;
  /** Pavilion depth recessed backward (-Z) behind girdle */
  pavilionH: number;
  /** Outer crystal tint */
  bodyColor: number;
  /** Beer-Lambert internal absorption color */
  attenuationColor: number;
  /** Internal glowing faceted fire core color */
  fireColor: number;
  /** Optional hotter/brighter lower-pavilion fire accent for authentic Snell internal fire gradient */
  fireColorHot?: number;
  /** Emissive intensity of inner faceted fire core */
  fireIntensity: number;
  /** Reflective metallic jeweler foil dish behind the gem */
  foilColor: number;
  /** Refractive index (realistic gemstone corundum/ruby/sapphire ~1.78, topaz/quartz ~1.82, diamond ~1.92) */
  ior: number;
  /** Chromatic dispersion strength (Three.js r164+ MeshPhysicalMaterial.dispersion) */
  dispersion: number;
  /** Thin-film iridescence strength */
  iridescence: number;
  /** Transmission (0..1) */
  transmission: number;
  /** Surface roughness */
  roughness: number;
  /** Optional sparkle multiplier (default 1.0) */
  sparkleStrength?: number;
}

/**
 * Calibrated gemstone socket specs measured directly off the 11 normalized gemmed portrait seal GLBs
 * (each normalized to canonical inner aperture radius = 0.600 centered at (0, 0)).
 */
export const SEAL_GEM_SOCKETS: Record<string, readonly SealGemSocketSpec[]> = {
  "ranked-bronze-1": [
    {
      id: "top-amber",
      cut: "diamond",
      x: 0,
      y: 0.732,
      z: 0.036,
      rotX: (-2.5 * Math.PI) / 180,
      rx: 0.111,
      ry: 0.162,
      crownH: 0.040,
      pavilionH: 0.020,
      bodyColor: 0xff981c,
      attenuationColor: 0xb02e02,
      fireColor: 0xffa824,
      fireColorHot: 0xffe066,
      fireIntensity: 1.45,
      foilColor: 0xc86e18,
      ior: 1.82,
      dispersion: 0.34,
      iridescence: 0.14,
      transmission: 0.86,
      roughness: 0.015,
    },
  ],
  "ranked-silver-1": [
    {
      id: "top-white-diamond",
      cut: "diamond",
      x: 0,
      y: 0.664,
      z: 0.072,
      rotX: (-6.0 * Math.PI) / 180,
      rx: 0.109,
      ry: 0.153,
      crownH: 0.038,
      pavilionH: 0.020,
      bodyColor: 0xdcf0ff,
      attenuationColor: 0x5c88c4,
      fireColor: 0xc8e4ff,
      fireColorHot: 0xf4fbff,
      fireIntensity: 1.15,
      foilColor: 0x9abce0,
      ior: 1.92,
      dispersion: 0.45,
      iridescence: 0.22,
      transmission: 0.88,
      roughness: 0.012,
      sparkleStrength: 1.25,
    },
  ],
  "ranked-gold-1": [
    {
      id: "top-imperial-topaz",
      cut: "diamond",
      x: 0,
      y: 0.675,
      z: 0.054,
      rotX: (-1.5 * Math.PI) / 180,
      rx: 0.110,
      ry: 0.155,
      crownH: 0.040,
      pavilionH: 0.020,
      bodyColor: 0xffd236,
      attenuationColor: 0xb86204,
      fireColor: 0xffcf38,
      fireColorHot: 0xfff29a,
      fireIntensity: 1.38,
      foilColor: 0xd4961c,
      ior: 1.84,
      dispersion: 0.38,
      iridescence: 0.14,
      transmission: 0.86,
      roughness: 0.014,
      sparkleStrength: 1.15,
    },
  ],
  "ranked-platinum-1": [
    {
      id: "top-aquamarine",
      cut: "diamond",
      x: 0,
      y: 0.777,
      z: 0.064,
      rotX: (-3.5 * Math.PI) / 180,
      rx: 0.120,
      ry: 0.165,
      crownH: 0.040,
      pavilionH: 0.020,
      bodyColor: 0x38ecfa,
      attenuationColor: 0x0a7c8c,
      fireColor: 0x4ef4ff,
      fireColorHot: 0xb8ffff,
      fireIntensity: 1.32,
      foilColor: 0x1ca8be,
      ior: 1.84,
      dispersion: 0.36,
      iridescence: 0.18,
      transmission: 0.87,
      roughness: 0.014,
      sparkleStrength: 1.15,
    },
  ],
  "ranked-diamond-1": [
    {
      id: "top-frost-sapphire",
      cut: "diamond",
      x: 0,
      y: 0.752,
      z: 0.028,
      rotX: (-15.5 * Math.PI) / 180,
      rx: 0.114,
      ry: 0.152,
      crownH: 0.024,
      pavilionH: 0.014,
      bodyColor: 0x26b8ff,
      attenuationColor: 0x0640b8,
      fireColor: 0x3cc4ff,
      fireColorHot: 0x9ceeff,
      fireIntensity: 1.30,
      foilColor: 0x1874dc,
      ior: 1.88,
      dispersion: 0.40,
      iridescence: 0.16,
      transmission: 0.87,
      roughness: 0.012,
      sparkleStrength: 1.25,
    },
  ],
  "ranked-mythic": [
    {
      id: "top-phoenix-garnet",
      cut: "diamond",
      x: 0,
      y: 0.742,
      z: 0.112,
      rotX: (-11.5 * Math.PI) / 180,
      rx: 0.072,
      ry: 0.104,
      crownH: 0.025,
      pavilionH: 0.014,
      bodyColor: 0xff6a10,
      attenuationColor: 0x901404,
      fireColor: 0xff7814,
      fireColorHot: 0xffd242,
      fireIntensity: 1.32,
      foilColor: 0xc84c0e,
      ior: 1.84,
      dispersion: 0.34,
      iridescence: 0.14,
      transmission: 0.86,
      roughness: 0.014,
      sparkleStrength: 1.18,
    },
    {
      id: "bot-royal-ruby",
      cut: "hex-round",
      x: 0,
      y: -0.722,
      z: 0.130,
      rx: 0.149,
      ry: 0.149,
      crownH: 0.044,
      pavilionH: 0.024,
      bodyColor: 0xe41816,
      attenuationColor: 0x640208,
      fireColor: 0xf4340e,
      fireColorHot: 0xffc824,
      fireIntensity: 1.65,
      foilColor: 0xb82810,
      ior: 1.84,
      dispersion: 0.36,
      iridescence: 0.12,
      transmission: 0.86,
      roughness: 0.013,
      sparkleStrength: 1.30,
    },
  ],
  "patreon-initiate": [
    {
      id: "top-smoky-topaz",
      cut: "diamond",
      x: 0,
      y: 0.683,
      z: 0.094,
      rotX: (-4.5 * Math.PI) / 180,
      rx: 0.064,
      ry: 0.080,
      crownH: 0.028,
      pavilionH: 0.014,
      bodyColor: 0xde883e,
      attenuationColor: 0x682c0c,
      fireColor: 0xffad58,
      fireColorHot: 0xffe0a0,
      fireIntensity: 1.28,
      foilColor: 0xb87034,
      ior: 1.80,
      dispersion: 0.30,
      iridescence: 0.12,
      transmission: 0.84,
      roughness: 0.018,
    },
  ],
  "patreon-adept": [
    {
      id: "top-moonstone-pearl",
      cut: "teardrop",
      x: 0,
      y: 0.662,
      z: 0.070,
      rotX: (-7.5 * Math.PI) / 180,
      rx: 0.068,
      ry: 0.111,
      crownH: 0.044,
      pavilionH: 0.016,
      bodyColor: 0xd4eefc,
      attenuationColor: 0x5c98be,
      fireColor: 0xeaf8ff,
      fireColorHot: 0xffffff,
      fireIntensity: 0.82,
      foilColor: 0xaed4ec,
      ior: 1.56,
      dispersion: 0.24,
      iridescence: 0.72,
      transmission: 0.56,
      roughness: 0.045,
      sparkleStrength: 0.55,
    },
  ],
  "patreon-mage": [
    {
      id: "top-stormglass-cyan",
      cut: "diamond",
      x: 0.001,
      y: 0.696,
      z: 0.056,
      rotX: (-6.0 * Math.PI) / 180,
      rx: 0.064,
      ry: 0.087,
      crownH: 0.019,
      pavilionH: 0.012,
      bodyColor: 0x00dcff,
      attenuationColor: 0x004c98,
      fireColor: 0x1ee6ff,
      fireColorHot: 0x9cf8ff,
      fireIntensity: 1.52,
      foilColor: 0x0084cc,
      ior: 1.84,
      dispersion: 0.34,
      iridescence: 0.14,
      transmission: 0.86,
      roughness: 0.014,
      sparkleStrength: 1.18,
    },
  ],
  "patreon-archmage": [
    {
      id: "top-astral-kite",
      cut: "kite",
      x: 0,
      y: 0.710,
      z: 0.068,
      rotX: (-3.5 * Math.PI) / 180,
      rx: 0.044,
      ry: 0.105,
      ryBottom: 0.125,
      crownH: 0.021,
      pavilionH: 0.012,
      bodyColor: 0x94c2ff,
      attenuationColor: 0x264498,
      fireColor: 0xaed4ff,
      fireColorHot: 0xe6f2ff,
      fireIntensity: 1.24,
      foilColor: 0x628ad4,
      ior: 1.88,
      dispersion: 0.38,
      iridescence: 0.12,
      transmission: 0.86,
      roughness: 0.013,
      sparkleStrength: 1.22,
    },
  ],
  "patreon-benefactor": [
    {
      id: "top-crimson-hex-ruby",
      cut: "hexagon",
      x: 0,
      y: 0.718,
      z: 0.058,
      rotX: (-3.5 * Math.PI) / 180,
      rx: 0.083,
      ry: 0.135,
      crownH: 0.023,
      pavilionH: 0.014,
      bodyColor: 0xde0a28,
      attenuationColor: 0x52000e,
      fireColor: 0xe81430,
      fireColorHot: 0xff6c48,
      fireIntensity: 1.40,
      foilColor: 0x92081c,
      ior: 1.82,
      dispersion: 0.30,
      iridescence: 0.08,
      transmission: 0.85,
      roughness: 0.014,
      sparkleStrength: 1.22,
    },
  ],
};

function pushFacetTri(
  positions: number[],
  a: [number, number, number],
  b: [number, number, number],
  c: [number, number, number],
): void {
  positions.push(a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]);
}

function createJewelerCutGeometry(
  spec: SealGemSocketSpec,
  scaleXY = 1,
  scaleZ = 1,
  crownOnly = false,
): THREE.BufferGeometry {
  if (spec.cut === "teardrop") {
    return createTeardropPearlGeometry(
      spec.rx * scaleXY,
      spec.ry * scaleXY,
      (spec.crownH + spec.pavilionH) * scaleZ,
    );
  }

  const rx = spec.rx * scaleXY;
  const ry = spec.ry * scaleXY;
  const ryBot = (spec.ryBottom ?? spec.ry) * scaleXY;
  const crownH = spec.crownH * scaleZ;
  const pavH = spec.pavilionH * scaleZ;

  if (spec.cut === "hex-round") {
    const positions: number[] = [];
    const nHex = 6;
    const hexOffset = Math.PI / 2;
    const girdle12: Array<[number, number, number]> = [];
    for (let k = 0; k < 12; k++) {
      const a = hexOffset + (k / 12) * Math.PI * 2;
      girdle12.push([Math.cos(a) * rx, Math.sin(a) * ry, 0]);
    }
    const hexShoulder: Array<[number, number, number]> = [];
    const hexTable: Array<[number, number, number]> = [];
    const shoulderScale = 0.80;
    const tableScale = 0.48;
    const shoulderZ = crownH * 0.44;
    const tableZ = crownH;
    for (let i = 0; i < nHex; i++) {
      const a = hexOffset + (i / nHex) * Math.PI * 2;
      hexShoulder.push([Math.cos(a) * rx * shoulderScale, Math.sin(a) * ry * shoulderScale, shoulderZ]);
      hexTable.push([Math.cos(a) * rx * tableScale, Math.sin(a) * ry * tableScale, tableZ]);
    }
    const hexStarMid: Array<[number, number, number]> = [];
    for (let i = 0; i < nHex; i++) {
      const j = (i + 1) % nHex;
      const mx = 0.5 * (hexShoulder[i]![0] + hexShoulder[j]![0]) * 0.90;
      const my = 0.5 * (hexShoulder[i]![1] + hexShoulder[j]![1]) * 0.90;
      hexStarMid.push([mx, my, crownH * 0.72]);
    }
    const tableCenter: [number, number, number] = [0, 0, tableZ + crownH * 0.14];
    const culet: [number, number, number] = [0, 0, -pavH];

    for (let i = 0; i < nHex; i++) {
      const j = (i + 1) % nHex;
      const g0 = girdle12[i * 2]!;
      const gm = girdle12[i * 2 + 1]!;
      const g1 = girdle12[(j * 2) % 12]!;
      const sh0 = hexShoulder[i]!;
      const sh1 = hexShoulder[j]!;
      const sm = hexStarMid[i]!;
      const t0 = hexTable[i]!;
      const t1 = hexTable[j]!;

      pushFacetTri(positions, tableCenter, t0, t1);
      pushFacetTri(positions, t0, sm, t1);
      pushFacetTri(positions, t0, sh0, sm);
      pushFacetTri(positions, t1, sm, sh1);
      pushFacetTri(positions, sh0, gm, sm);
      pushFacetTri(positions, sm, gm, sh1);
      pushFacetTri(positions, g0, gm, sh0);
      pushFacetTri(positions, gm, g1, sh1);

      if (!crownOnly) {
        pushFacetTri(positions, gm, g0, culet);
        pushFacetTri(positions, g1, gm, culet);
      }
    }

    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
    geo.computeVertexNormals();
    return geo;
  }

  let ring2d: Array<[number, number]>;
  if (spec.cut === "kite") {
    ring2d = [
      [0, ry],
      [-rx, 0],
      [0, -ryBot],
      [rx, 0],
    ];
  } else if (spec.cut === "hexagon") {
    ring2d = [
      [0, ry],
      [-rx, ry * 0.58],
      [-rx, -ry * 0.58],
      [0, -ry],
      [rx, -ry * 0.58],
      [rx, ry * 0.58],
    ];
  } else {
    const sides = spec.cut === "round" ? 16 : spec.cut === "octagon" ? 8 : 4;
    const offset =
      spec.cut === "round" ? Math.PI / 16 : spec.cut === "octagon" ? Math.PI / 8 : Math.PI / 2;
    ring2d = [];
    for (let i = 0; i < sides; i++) {
      const a = offset + (i / sides) * Math.PI * 2;
      ring2d.push([Math.cos(a) * rx, Math.sin(a) * ry]);
    }
  }

  const n = ring2d.length;
  const tableScale = n === 4 ? 0.40 : n === 6 ? 0.36 : n >= 12 ? 0.54 : 0.50;
  const starScale = n === 4 ? 0.72 : 0.76;
  const starZ = crownH * 0.56;
  const girdleZ = 0;
  const tableZ = crownH;

  const girdle: Array<[number, number, number]> = ring2d.map(([x, y]) => [x, y, girdleZ]);
  const table: Array<[number, number, number]> = ring2d.map(([x, y]) => [
    x * tableScale,
    y * tableScale,
    tableZ,
  ]);
  const starMid: Array<[number, number, number]> = [];
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    const mx = 0.5 * (ring2d[i]![0] + ring2d[j]![0]) * starScale;
    const my = 0.5 * (ring2d[i]![1] + ring2d[j]![1]) * starScale;
    starMid.push([mx, my, starZ]);
  }

  const apexLift = n === 6 ? 0.16 : n === 4 ? 0.13 : 0.08;
  const tableCenter: [number, number, number] = [0, 0, tableZ + crownH * apexLift];
  const culet: [number, number, number] = [0, 0, -pavH];

  const positions: number[] = [];
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    const g0 = girdle[i]!;
    const g1 = girdle[j]!;
    const t0 = table[i]!;
    const t1 = table[j]!;
    const s = starMid[i]!;

    pushFacetTri(positions, tableCenter, t0, t1);
    pushFacetTri(positions, t0, s, t1);
    pushFacetTri(positions, t0, g0, s);
    pushFacetTri(positions, t1, s, g1);
    pushFacetTri(positions, g0, g1, s);
    if (!crownOnly) {
      pushFacetTri(positions, g1, g0, culet);
    }
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.computeVertexNormals();
  return geo;
}

function applyPavilionFireGradient(
  geo: THREE.BufferGeometry,
  spec: SealGemSocketSpec,
): void {
  const pos = geo.getAttribute("position");
  const colors = new Float32Array(pos.count * 3);
  const deepCol = new THREE.Color(spec.attenuationColor).lerp(new THREE.Color(spec.fireColor), 0.42);
  const midCol = new THREE.Color(spec.fireColor);
  const hotCol = new THREE.Color(spec.fireColorHot ?? spec.fireColor);
  const tmp = new THREE.Color();

  const invRx = 1 / Math.max(0.01, spec.rx * 0.70);
  const invRy = 1 / Math.max(0.01, spec.ry * 0.70);

  for (let i = 0; i < pos.count; i++) {
    const vx = pos.getX(i) * invRx;
    const vy = pos.getY(i) * invRy;
    const hotFactor = THREE.MathUtils.clamp(0.45 - vy * 0.42 + vx * 0.24, 0, 1);
    if (hotFactor < 0.5) {
      tmp.copy(deepCol).lerp(midCol, hotFactor * 2.0);
    } else {
      tmp.copy(midCol).lerp(hotCol, (hotFactor - 0.5) * 2.0);
    }
    colors[i * 3] = tmp.r;
    colors[i * 3 + 1] = tmp.g;
    colors[i * 3 + 2] = tmp.b;
  }
  geo.setAttribute("color", new THREE.BufferAttribute(colors, 3));
}

let cachedStarGlintTexture: THREE.CanvasTexture | null = null;
function getStarGlintTexture(): THREE.CanvasTexture | null {
  if (cachedStarGlintTexture) return cachedStarGlintTexture;
  if (typeof document === "undefined") return null;

  const size = 96;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  const c = size / 2;
  ctx.clearRect(0, 0, size, size);

  const core = ctx.createRadialGradient(c, c, 0, c, c, c * 0.42);
  core.addColorStop(0, "rgba(255,255,255,1.0)");
  core.addColorStop(0.22, "rgba(255,255,255,0.72)");
  core.addColorStop(0.55, "rgba(255,255,255,0.14)");
  core.addColorStop(1, "rgba(255,255,255,0.0)");
  ctx.fillStyle = core;
  ctx.fillRect(0, 0, size, size);

  const drawRay = (angleRad: number, len: number, width: number, alpha: number) => {
    ctx.save();
    ctx.translate(c, c);
    ctx.rotate(angleRad);
    const g = ctx.createLinearGradient(-len, 0, len, 0);
    g.addColorStop(0, "rgba(255,255,255,0)");
    g.addColorStop(0.42, `rgba(255,255,255,${alpha * 0.45})`);
    g.addColorStop(0.5, `rgba(255,255,255,${alpha})`);
    g.addColorStop(0.58, `rgba(255,255,255,${alpha * 0.45})`);
    g.addColorStop(1, "rgba(255,255,255,0)");
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.ellipse(0, 0, len, width, 0, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  };

  drawRay(0, c * 0.94, 1.35, 0.95);
  drawRay(Math.PI / 2, c * 0.94, 1.35, 0.95);
  drawRay(Math.PI / 4, c * 0.46, 0.95, 0.45);
  drawRay(-Math.PI / 4, c * 0.46, 0.95, 0.45);

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  cachedStarGlintTexture = tex;
  return tex;
}

function createJewelScintillationMaterial(
  spec: SealGemSocketSpec,
  phase: number,
): THREE.ShaderMaterial {
  const glintTint = new THREE.Color(spec.fireColorHot ?? spec.bodyColor).lerp(
    new THREE.Color(0xffffff),
    0.58,
  );
  const fireTint = new THREE.Color(spec.fireColorHot ?? spec.fireColor);
  const strength = spec.sparkleStrength ?? 1.0;

  return new THREE.ShaderMaterial({
    transparent: true,
    depthWrite: false,
    blending: THREE.AdditiveBlending,
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
    uniforms: {
      uTime: { value: 0 },
      uPhase: { value: phase },
      uGlintColor: { value: glintTint },
      uFireColor: { value: fireTint },
      uStrength: { value: strength },
    },
    vertexShader: /* glsl */ `
      varying vec3 vViewPos;
      varying vec3 vLocalPos;
      void main() {
        vLocalPos = position;
        vec4 mv = modelViewMatrix * vec4(position, 1.0);
        vViewPos = -mv.xyz;
        gl_Position = projectionMatrix * mv;
      }
    `,
    fragmentShader: /* glsl */ `
      uniform float uTime;
      uniform float uPhase;
      uniform vec3 uGlintColor;
      uniform vec3 uFireColor;
      uniform float uStrength;
      varying vec3 vViewPos;
      varying vec3 vLocalPos;

      void main() {
        vec3 N = normalize(cross(dFdx(-vViewPos), dFdy(-vViewPos)));
        if (N.z < 0.0) N = -N;
        vec3 V = normalize(vViewPos);
        float ndv = clamp(dot(N, V), 0.0, 1.0);
        float isBevel = smoothstep(0.985, 0.86, ndv);

        float t = uTime * 0.65 + uPhase;
        vec3 L1 = normalize(vec3(-0.58 + 0.10 * sin(t),  0.72 + 0.08 * cos(t * 0.8), 0.85));
        vec3 L2 = normalize(vec3( 0.66 + 0.12 * cos(t * 0.9),  0.48 + 0.10 * sin(t), 0.78));
        vec3 L3 = normalize(vec3(-0.28 + 0.16 * cos(t * 1.1), -0.62 + 0.10 * sin(t * 0.7), 0.82));
        vec3 L4 = normalize(vec3( 0.42 + 0.14 * sin(t * 1.3), -0.54 + 0.12 * cos(t * 0.6), 0.76));
        vec3 L5 = normalize(vec3(-0.78, 0.24, 0.68));

        float s1 = pow(max(dot(N, normalize(L1 + V)), 0.0), 110.0);
        float s2 = pow(max(dot(N, normalize(L2 + V)), 0.0), 130.0);
        float s3 = pow(max(dot(N, normalize(L3 + V)), 0.0), 120.0);
        float s4 = pow(max(dot(N, normalize(L4 + V)), 0.0), 140.0);
        float s5 = pow(max(dot(N, normalize(L5 + V)), 0.0), 85.0);

        float pinpoint = (s1 * 1.15 + s2 * 0.95 + s3 * 0.85 + s4 * 0.80 + s5 * 0.65) * (0.28 + 0.92 * isBevel);

        float rFire = pow(max(dot(N, normalize(L1 + vec3(0.05, 0.0, 0.0) + V)), 0.0), 48.0);
        float gFire = pow(max(dot(N, normalize(L1 + V)), 0.0), 48.0);
        float bFire = pow(max(dot(N, normalize(L1 + vec3(-0.05, 0.03, 0.0) + V)), 0.0), 48.0);
        vec3 prism = vec3(rFire, gFire, bFire) * isBevel * 0.42;

        float fresnel = pow(1.0 - ndv, 3.2) * isBevel;
        float lowerBounce = clamp(-vLocalPos.y * 6.0 + 0.25, 0.0, 1.0) * isBevel * 0.14;

        vec3 col =
          uGlintColor * pinpoint * 0.95 +
          prism * mix(vec3(1.0), uGlintColor, 0.45) +
          uFireColor * (fresnel * 0.34 + lowerBounce);

        col *= uStrength;
        float alpha = clamp(max(max(col.r, col.g), col.b), 0.0, 0.92);
        if (alpha < 0.01) discard;
        gl_FragColor = vec4(col, alpha);
      }
    `,
  });
}

export interface DisposableGemAttachment {
  group: THREE.Group;
  update(timeSec: number): void;
  dispose(): void;
}

/**
 * Build five-layer jeweler-grade refractive & sparkling gemstones for any normalized portrait seal GLB.
 * Pass `fastTabletop: true` on the live match tabletop so tiny seat gems use opaque Fresnel/clearcoat
 * reflections instead of triggering Three.js's full-scene transmission second render pass.
 */
export function buildSealGemOverlays(
  sealId: string,
  options?: { fastTabletop?: boolean },
): DisposableGemAttachment | null {
  const specs = SEAL_GEM_SOCKETS[sealId];
  if (!specs || specs.length === 0) return null;
  const fastTabletop = options?.fastTabletop === true;

  const root = new THREE.Group();
  root.name = "SealRefractiveGemOverlays";
  const geometries: THREE.BufferGeometry[] = [];
  const materials: THREE.Material[] = [];
  const animatedGlints: THREE.ShaderMaterial[] = [];
  const animatedStars: Array<{
    sprite: THREE.Sprite;
    baseScale: number;
    baseOpacity: number;
    phase: number;
  }> = [];

  const starTex = getStarGlintTexture();

  specs.forEach((spec, idx) => {
    const gemGroup = new THREE.Group();
    gemGroup.name = `Gem_${spec.id}`;
    gemGroup.position.set(spec.x, spec.y, spec.z);
    if (spec.rotX) gemGroup.rotation.x = spec.rotX;
    root.add(gemGroup);

    const isSmooth = spec.cut === "teardrop";
    const phase = idx * 2.1 + spec.y * 5.3;

    if (!fastTabletop) {
      const foilGeo = createJewelerCutGeometry(spec, 0.90, 0.45);
      const foilMat = new THREE.MeshStandardMaterial({
        color: spec.foilColor,
        emissive: spec.attenuationColor,
        emissiveIntensity: 0.36,
        metalness: 0.84,
        roughness: 0.24,
        flatShading: !isSmooth,
        envMapIntensity: 0.95,
      });
      geometries.push(foilGeo);
      materials.push(foilMat);
      const foilMesh = new THREE.Mesh(foilGeo, foilMat);
      foilMesh.position.z = -0.004;
      gemGroup.add(foilMesh);

      const fireGeo = createJewelerCutGeometry(spec, 0.72, 0.52);
      applyPavilionFireGradient(fireGeo, spec);
      const fireMat = new THREE.MeshStandardMaterial({
        color: 0xffffff,
        vertexColors: true,
        emissive: spec.fireColor,
        emissiveIntensity: spec.fireIntensity * 0.72,
        metalness: 0.14,
        roughness: isSmooth ? 0.22 : 0.18,
        flatShading: !isSmooth,
        envMapIntensity: 0.65,
      });
      geometries.push(fireGeo);
      materials.push(fireMat);
      const fireMesh = new THREE.Mesh(fireGeo, fireMat);
      fireMesh.position.z = -spec.pavilionH * 0.14;
      if (spec.cut === "hex-round") {
        fireMesh.rotation.z = Math.PI / 6;
      }
      gemGroup.add(fireMesh);
    }

    const specTint = new THREE.Color(spec.bodyColor).lerp(new THREE.Color(0xffffff), 0.62);
    const shellGeo = createJewelerCutGeometry(spec, 1.0, 1.0);
    const shellMat = new THREE.MeshPhysicalMaterial(
      fastTabletop
        ? {
            color: spec.bodyColor,
            emissive: spec.attenuationColor,
            emissiveIntensity: isSmooth ? 0.24 : 0.30,
            metalness: 0.12,
            roughness: Math.max(0.03, spec.roughness),
            flatShading: !isSmooth,
            ior: spec.ior,
            clearcoat: isSmooth ? 0.96 : 0.88,
            clearcoatRoughness: isSmooth ? 0.03 : 0.012,
            specularIntensity: 1.0,
            specularColor: specTint,
            reflectivity: 0.96,
            iridescence: Math.max(spec.iridescence, 0.28),
            iridescenceIOR: 1.54,
            envMapIntensity: 1.48,
          }
        : {
            color: spec.bodyColor,
            emissive: spec.attenuationColor,
            emissiveIntensity: isSmooth ? 0.14 : 0.18,
            metalness: 0.0,
            roughness: spec.roughness,
            flatShading: !isSmooth,
            transmission: spec.transmission,
            ior: spec.ior,
            thickness: Math.max(0.28, (spec.crownH + spec.pavilionH) * 6.5),
            attenuationColor: new THREE.Color(spec.attenuationColor),
            attenuationDistance: 0.07,
            dispersion: spec.dispersion,
            clearcoat: isSmooth ? 0.90 : 0.72,
            clearcoatRoughness: isSmooth ? 0.04 : 0.012,
            specularIntensity: 0.95,
            specularColor: specTint,
            reflectivity: 0.90,
            iridescence: spec.iridescence,
            iridescenceIOR: 1.54,
            envMapIntensity: 1.12,
          },
    );
    geometries.push(shellGeo);
    materials.push(shellMat);
    const shellMesh = new THREE.Mesh(shellGeo, shellMat);
    gemGroup.add(shellMesh);

    if (!isSmooth) {
      const glintGeo = createJewelerCutGeometry(spec, 1.002, 1.004, true);
      const glintMat = createJewelScintillationMaterial(spec, phase);
      geometries.push(glintGeo);
      materials.push(glintMat);
      animatedGlints.push(glintMat);
      const glintMesh = new THREE.Mesh(glintGeo, glintMat);
      glintMesh.renderOrder = 2;
      gemGroup.add(glintMesh);

      if (starTex) {
        const starTint = new THREE.Color(spec.fireColorHot ?? spec.bodyColor).lerp(
          new THREE.Color(0xffffff),
          0.74,
        );
        const baseOpacity = Math.min(0.88, 0.68 * (spec.sparkleStrength ?? 1.0));
        const starMat = new THREE.SpriteMaterial({
          map: starTex,
          color: starTint,
          transparent: true,
          opacity: baseOpacity,
          blending: THREE.AdditiveBlending,
          depthWrite: false,
          depthTest: true,
        });
        materials.push(starMat);
        const star = new THREE.Sprite(starMat);
        const baseScale = Math.min(spec.rx, spec.ry) * 0.72;
        star.scale.set(baseScale, baseScale, 1);
        star.position.set(-spec.rx * 0.30, spec.ry * 0.32, spec.crownH * 1.02);
        star.renderOrder = 3;
        gemGroup.add(star);
        animatedStars.push({ sprite: star, baseScale, baseOpacity, phase });
      }
    }
  });

  const update = (timeSec: number) => {
    for (const m of animatedGlints) {
      m.uniforms.uTime!.value = timeSec;
    }
    for (const s of animatedStars) {
      const twinkle = 0.74 + 0.26 * Math.sin(timeSec * 2.3 + s.phase);
      const sc = s.baseScale * (0.88 + 0.20 * Math.sin(timeSec * 2.3 + s.phase));
      s.sprite.scale.set(sc, sc, 1);
      (s.sprite.material as THREE.SpriteMaterial).opacity = s.baseOpacity * twinkle;
    }
  };

  return {
    group: root,
    update,
    dispose() {
      for (const g of geometries) g.dispose();
      for (const m of materials) m.dispose();
    },
  };
}
