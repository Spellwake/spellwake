import * as THREE from "three";
import { cleanCardCornerWedges, sharedWebGLStudio } from "@spellwake/stage-3d";

export type FoilFinishId =
  | "nonfoil"
  | "traditional"
  | "etched"
  | "galaxy"
  | "surge"
  | "fractured"
  | "halo"
  | "gilded"
  | "neon_ink"
  | "pattern_foil"
  | "double_rainbow"
  | "confetti"
  | "oil_slick"
  | "textured"
  | "raised_foil"
  | "ripple"
  | "first_place"
  | "silver_scroll";

export type NeonInkColor =
  | "blue"
  | "green"
  | "pink"
  | "purple"
  | "red"
  | "yellow"
  | "rainbow"
  | "multicolor";

export type PatternFoilKind =
  | "step_and_compleat"
  | "mana_foil"
  | "dragonscale"
  | "chocobo_track"
  | "singularity"
  | "vault";

export type CardBorderColor =
  | "black"
  | "white"
  | "silver"
  | "gold"
  | "borderless";

const SHADER_INDEX: Readonly<Record<FoilFinishId, number>> = {
  nonfoil: 0,
  traditional: 1,
  etched: 2,
  galaxy: 3,
  surge: 4,
  fractured: 5,
  halo: 6,
  gilded: 7,
  neon_ink: 8,
  pattern_foil: 9,
  double_rainbow: 10,
  confetti: 11,
  oil_slick: 12,
  textured: 13,
  raised_foil: 14,
  ripple: 15,
  first_place: 16,
  silver_scroll: 17,
};

const PATTERN_INDEX: Readonly<Record<PatternFoilKind, number>> = {
  step_and_compleat: 0,
  mana_foil: 1,
  dragonscale: 2,
  chocobo_track: 3,
  singularity: 4,
  vault: 5,
};

const NEON_RGB: Readonly<Record<NeonInkColor, [number, number, number]>> = {
  blue: [0.06, 0.72, 1.0],
  green: [0.16, 1.0, 0.36],
  pink: [1.0, 0.14, 0.68],
  purple: [0.76, 0.24, 1.0],
  red: [1.0, 0.18, 0.14],
  yellow: [1.0, 0.92, 0.14],
  rainbow: [1.0, 1.0, 1.0],
  multicolor: [1.0, 0.65, 0.25],
};

const BORDER_FILL_HEX: Readonly<Record<CardBorderColor, string>> = {
  black: "#0a0a0c",
  white: "#ede9de",
  silver: "#b8bec8",
  gold: "#c9a24b",
  borderless: "#0a0a0c",
};

const CARD_W = 1.0;
const CARD_H = 1040 / 745;
const CORNER_R = 0.047;

const FOIL_VERTEX_SHADER = /* glsl */ `
  varying vec2 vUv;
  varying vec3 vWorldPos;
  varying vec3 vWorldNormal;
  varying vec3 vWorldTangent;
  varying vec3 vWorldBitangent;

  void main() {
    vUv = uv;
    vec4 worldPos = modelMatrix * vec4(position, 1.0);
    vWorldPos = worldPos.xyz;
    mat3 nMat = mat3(modelMatrix);
    vWorldNormal = normalize(nMat * normal);
    vWorldTangent = normalize(nMat * vec3(1.0, 0.0, 0.0));
    vWorldBitangent = normalize(nMat * vec3(0.0, 1.0, 0.0));
    gl_Position = projectionMatrix * viewMatrix * worldPos;
  }
`;

const FOIL_FRAGMENT_SHADER = /* glsl */ `
  precision highp float;

  uniform sampler2D uCardTex;
  uniform sampler2D uMaskTex;
  uniform sampler2D uNormalTex;
  uniform sampler2D uPatternTex;
  uniform int uFinish;
  uniform float uTime;
  uniform float uTiltX;
  uniform float uTiltY;
  uniform float uEffectIntensity;
  uniform float uStudioMode;
  uniform float uLightSweep;
  uniform vec3 uLight1;
  uniform vec3 uLight2;
  uniform vec3 uLight3;
  uniform vec2 uHaloCenter;
  uniform vec2 uAnchors[6];
  uniform float uHasGlints;
  uniform float uHover;
  uniform vec3 uNeonColor;
  uniform float uNeonRainbow;
  uniform int uPatternKind;
  uniform vec3 uBorderTint;
  uniform float uHasSerial;

  varying vec2 vUv;
  varying vec3 vWorldPos;
  varying vec3 vWorldNormal;
  varying vec3 vWorldTangent;
  varying vec3 vWorldBitangent;

  const float PI = 3.14159265359;
  const float TAU = 6.28318530718;

  float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
  }

  vec2 hash22(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
  }

  vec3 hash32(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yxz + 33.33);
    return fract((p3.xxy + p3.yzz) * p3.zyx);
  }

  float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(
      mix(hash12(i), hash12(i + vec2(1.0, 0.0)), u.x),
      mix(hash12(i + vec2(0.0, 1.0)), hash12(i + vec2(1.0, 1.0)), u.x),
      u.y
    );
  }

  float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.80, -0.60, 0.60, 0.80);
    for (int i = 0; i < 4; i++) {
      v += a * vnoise(p);
      p = rot * p * 2.02 + vec2(17.3, 9.1);
      a *= 0.5;
    }
    return v;
  }

  // Physical Airy Thin-Film Optical Interference (650nm, 532nm, 465nm)
  vec3 airyThinFilm(float opdNm, float sat) {
    vec3 lambda = vec3(650.0, 532.0, 465.0);
    vec3 phase = TAU * (opdNm / lambda);
    vec3 c = 0.5 + 0.5 * cos(phase + vec3(0.0, 0.35, 0.72));
    c = pow(clamp(c, 0.0, 1.0), vec3(0.88));
    float lum = dot(c, vec3(0.2126, 0.7152, 0.0722));
    return mix(vec3(lum), c, sat);
  }

  vec3 petrolThinFilm(float opdNm) {
    vec3 lambda = vec3(620.0, 515.0, 445.0);
    vec3 c = 0.5 + 0.5 * cos(TAU * (opdNm / lambda) + vec3(1.1, 0.4, 2.2));
    c = pow(clamp(c, 0.0, 1.0), vec3(1.18));
    return c * vec3(0.92, 0.98, 1.05);
  }

  float ggxSpec(vec3 N, vec3 V, vec3 L, float rough) {
    vec3 H = normalize(V + L);
    float ndh = max(dot(N, H), 0.0);
    float ndv = max(dot(N, V), 0.001);
    float ndl = max(dot(N, L), 0.001);
    float a = max(rough * rough, 0.002);
    float a2 = a * a;
    float denom = ndh * ndh * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * denom * denom + 1e-5);
    float k = (rough + 1.0);
    k = (k * k) * 0.125;
    float gv = ndv / (ndv * (1.0 - k) + k);
    float gl = ndl / (ndl * (1.0 - k) + k);
    return min(D * gv * gl / (4.0 * ndv * ndl + 1e-4), 12.0);
  }

  float anisoSpec(vec3 N, vec3 T, vec3 B, vec3 V, vec3 L, float rx, float ry) {
    vec3 H = normalize(V + L);
    float ndh = max(dot(N, H), 0.0001);
    float tdh = dot(T, H);
    float bdh = dot(B, H);
    float ex = -2.0 * ((tdh * tdh) / (rx * rx) + (bdh * bdh) / (ry * ry)) / (1.0 + ndh);
    return exp(ex) / (4.0 * PI * rx * ry + 1e-4);
  }

  float clearcoatReflect(vec3 N, vec3 V, vec3 L1, vec3 L2, float rough) {
    float ndv = clamp(dot(N, V), 0.0, 1.0);
    float f0 = 0.04;
    float F = f0 + (1.0 - f0) * pow(1.0 - ndv, 5.0);
    float s = ggxSpec(N, V, L1, rough) * 0.55 + ggxSpec(N, V, L2, rough * 1.25) * 0.28;
    return s * (0.28 + 1.35 * F);
  }

  vec2 microGrating(vec2 aspUv, float tiltShift, float freq) {
    float a = aspUv.x * 0.82 + aspUv.y * 0.57;
    float b = aspUv.x * 0.82 - aspUv.y * 0.57;
    float ga = 0.5 + 0.5 * sin(a * freq + tiltShift * 9.0);
    float gb = 0.5 + 0.5 * sin(b * (freq * 0.93) - tiltShift * 7.5);
    return vec2(pow(ga * 0.6 + gb * 0.4, 1.5), (ga - 0.5) * 0.5 + (gb - 0.5) * 0.5);
  }

  float cardRimCatch(vec2 uv, vec3 N, vec3 V, float tilt) {
    vec2 e = min(uv, 1.0 - uv);
    float d = min(e.x, e.y * 1.396);
    float outerLip = smoothstep(0.0004, 0.0038, d) * (1.0 - smoothstep(0.0038, 0.010, d));
    float innerLip = smoothstep(0.036, 0.041, d) * (1.0 - smoothstep(0.041, 0.047, d)) * 0.45;
    vec2 dir = normalize(uv - 0.5 + vec2(1e-5));
    float sweep = 0.30 + 0.70 * pow(0.5 + 0.5 * cos(atan(dir.y, dir.x) - tilt * 2.4 - 0.7), 2.8);
    float graze = 0.35 + 0.65 * pow(1.0 - clamp(dot(N, V), 0.0, 1.0), 1.8);
    return (outerLip * 1.05 + innerLip) * sweep * graze;
  }

  vec4 voronoiFacet(vec2 x) {
    vec2 n = floor(x);
    vec2 f = fract(x);
    vec2 mg, mr, bestId = vec2(0.0);
    float md = 8.0;
    for (int j = -1; j <= 1; j++) {
      for (int i = -1; i <= 1; i++) {
        vec2 g = vec2(float(i), float(j));
        vec2 o = hash22(n + g);
        vec2 r = g + o - f;
        float d = dot(r, r);
        if (d < md) { md = d; mr = r; mg = g; bestId = n + g; }
      }
    }
    float edgeDist = 8.0;
    for (int j = -1; j <= 1; j++) {
      for (int i = -1; i <= 1; i++) {
        vec2 g = mg + vec2(float(i), float(j));
        vec2 o = hash22(n + g);
        vec2 r = g + o - f;
        if (dot(mr - r, mr - r) > 1e-5) {
          edgeDist = min(edgeDist, dot(0.5 * (mr + r), normalize(r - mr)));
        }
      }
    }
    return vec4(bestId, edgeDist, sqrt(md));
  }

  vec3 microFlakeSparkle(vec2 aspUv, vec3 N0, vec3 T, vec3 B, vec3 H1, vec3 H2, float density, float thresh, float power) {
    vec2 g = aspUv * density;
    vec2 id = floor(g);
    vec2 f = fract(g) - 0.5;
    vec3 h = hash32(id + 31.7);
    if (h.z < thresh) return vec3(0.0);
    vec3 nFlake = normalize(N0 + T * ((h.x - 0.5) * 1.45) + B * ((h.y - 0.5) * 1.45));
    float sp = pow(max(dot(nFlake, H1), 0.0), power) * 2.2 + pow(max(dot(nFlake, H2), 0.0), power * 0.85) * 1.3;
    float disc = smoothstep(0.44, 0.06, length(f));
    return vec3(sp * disc);
  }

  // Crisp Chromatic Star-Sparkle Glint (sweeps organically with light & tilt!)
  vec3 starGlintChromatic(vec2 uv, vec2 center, float size, float intensity, vec3 tint) {
    vec2 d = (uv - center) * vec2(1.0, 1.396);
    float r = length(d);
    if (r > size * 2.5) return vec3(0.0);
    float core = exp(-r * r / (size * size * 0.012));
    float halo = exp(-r * r / (size * size * 0.070)) * 0.22;
    float hSpike = exp(-abs(d.y) / (size * 0.018)) * exp(-abs(d.x) / (size * 0.86));
    float vSpike = exp(-abs(d.x) / (size * 0.018)) * exp(-abs(d.y) / (size * 0.86));
    vec2 dr = vec2(d.x + d.y, d.x - d.y) * 0.7071;
    float diagSpike = (
      exp(-abs(dr.y) / (size * 0.022)) * exp(-abs(dr.x) / (size * 0.36)) +
      exp(-abs(dr.x) / (size * 0.022)) * exp(-abs(dr.y) / (size * 0.36))
    ) * 0.32;
    float armMask = ((hSpike + vSpike) * 0.78 + diagSpike) * 0.78;
    vec3 coreCol = mix(vec3(1.0, 0.99, 0.97), tint, 0.24) * (core * 1.05 + halo);
    vec3 armCol = mix(vec3(1.0), tint, 0.54) * armMask;
    return (coreCol + armCol) * intensity;
  }

  void main() {
    vec2 uv = vUv;
    vec2 aspUv = vec2(uv.x, uv.y * 1.396);

    vec3 srgbAlbedo = texture2D(uCardTex, uv).rgb;
    vec3 albedo = pow(max(srgbAlbedo, vec3(0.0)), vec3(2.2));
    vec4 mask = texture2D(uMaskTex, uv);
    vec4 normData = texture2D(uNormalTex, uv);

    float artMask = mask.r;
    float frameMask = mask.g;
    float textProtect = mask.b;
    float holoStamp = mask.a;

    vec2 edgeBox = min(uv, 1.0 - uv);
    float innerCard = smoothstep(0.004, 0.016, edgeBox.x) * smoothstep(0.004, 0.014, edgeBox.y);
    float bottomCollector = smoothstep(0.006, 0.018, uv.y);
    float innerPlayfield = innerCard * bottomCollector;
    float outerBorder = 1.0 - innerPlayfield;

    float luma = dot(albedo, vec3(0.2126, 0.7152, 0.0722));
    float darkInk = smoothstep(0.24, 0.04, luma);
    float inkProtect = textProtect * darkInk;

    float foilRegion = clamp(artMask * 1.02 + frameMask * 1.06, 0.0, 1.0) * innerCard;
    foilRegion *= (1.0 - textProtect * 0.88);
    foilRegion *= (1.0 - inkProtect * 0.98);
    float inkTrans = smoothstep(0.02, 0.34, luma) * 0.78 + 0.22;

    vec2 sobelXY = (normData.rg * 2.0 - 1.0);
    float edgeMag = normData.b;
    float paperGrain = normData.a * 2.0 - 1.0;

    vec3 T = normalize(vWorldTangent);
    vec3 B = normalize(vWorldBitangent);
    vec3 N0 = normalize(vWorldNormal);
    vec3 V = normalize(cameraPosition - vWorldPos);

    vec3 L1 = normalize(uLight1);
    vec3 L2 = normalize(uLight2);
    vec3 L3 = normalize(uLight3);
    vec3 H1 = normalize(V + L1);
    vec3 H2 = normalize(V + L2);
    vec3 H3 = normalize(V + L3);

    float ndv = clamp(dot(N0, V), 0.0, 1.0);
    float fresnel = pow(1.0 - ndv, 3.2);

    float halfX = dot(H1, T);
    float halfY = dot(H1, B);
    float tiltAngle = (halfX * 1.85 + halfY * 1.35) + (uTiltY * 0.75 + uTiltX * 0.50);

    float diff1 = max(dot(N0, L1), 0.0);
    float diff2 = max(dot(N0, L2), 0.0);
    float baseLit = 0.72 + 0.24 * diff1 + 0.10 * diff2;
    vec3 col = albedo * mix(1.0, 0.74, inkProtect) * baseLit;

    float fx = uEffectIntensity * mix(1.0, 1.22, uStudioMode);
    float rimBevel = cardRimCatch(uv, N0, V, tiltAngle);
    vec2 grate = microGrating(aspUv, tiltAngle, 290.0);

    // =========================================================================
    // 0: NONFOIL - Authentic Satin Cellulose Cardstock
    // =========================================================================
    if (uFinish == 0) {
      float fiber = (vnoise(aspUv * 240.0) - 0.5) * 0.032 + paperGrain * 0.018;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.035 + fiber) + B * (sobelXY.y * 0.035 - fiber * 0.7));
      float rough = mix(0.64, 0.80, outerBorder);
      float s1 = ggxSpec(N, V, L1, rough) * 0.042 * (1.0 - inkProtect * 0.8);
      float s2 = ggxSpec(N, V, L2, rough + 0.10) * 0.022 * (1.0 - inkProtect * 0.8);
      col += vec3(1.0, 0.98, 0.95) * s1 + vec3(0.88, 0.93, 1.0) * s2;
    }

    // =========================================================================
    // 1: TRADITIONAL FOIL - Physical Airy Thin-Film + Ink-Transmissive Chrome + Clearcoat
    // =========================================================================
    else if (uFinish == 1) {
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.22 + grate.y * 0.04) + B * (sobelXY.y * 0.22 - grate.y * 0.035));
      float diag = uv.x * 0.84 + uv.y * 0.56;
      float opd = 380.0 + (diag * 640.0 + tiltAngle * 520.0 + (1.0 - ndv) * 420.0);
      vec3 iri = airyThinFilm(opd, 0.94);
      vec3 iri2 = airyThinFilm(opd * 0.72 + 190.0, 0.85);
      float sweepBand = exp(-pow(sin((diag * 1.45 + tiltAngle * 0.95) * PI), 2.0) * 2.8);
      float specCoat = clearcoatReflect(N, V, L1, L2, 0.11);
      float metalSpec = ggxSpec(N, V, L1, 0.19) * 0.22 + ggxSpec(N, V, L2, 0.26) * 0.12;

      float fm = foilRegion * mix(inkTrans, 0.92, frameMask * 0.75);
      vec3 foilTint = mix(iri, iri * (albedo * 1.35 + 0.22), artMask * 0.62);
      col *= mix(1.0, 0.92, fm * 0.45);
      col += foilTint * fm * (0.14 + 0.46 * sweepBand) * (0.76 + 0.44 * grate.x) * fx;
      col += mix(iri2, vec3(1.0, 0.99, 0.96), 0.35) * fm * metalSpec * fx;
      col += vec3(0.98, 0.99, 1.0) * specCoat * 0.42 * innerCard;
      col += mix(vec3(0.96, 0.98, 1.0), iri, 0.45) * rimBevel * (0.45 + 0.35 * sweepBand) * fx;
    }

    // =========================================================================
    // 2: ETCHED FOIL - Burnished Satin Metal + Ink-Preserving Micro-Glitter
    // =========================================================================
    else if (uFinish == 2) {
      // Real MTG Foil-Etched keeps the card's pigments deep, saturated, and legible
      // while adding a dark satin-metallic sheen and fine, crisp metallic micro-flecks
      // concentrated along the frame and light sweep (no chalky wash or static noise).
      float grit = (vnoise(aspUv * 210.0) - 0.5) * 0.08 + paperGrain * 0.04;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.28 + grit) + B * (sobelXY.y * 0.28 - grit));
      float etchZone = foilRegion * mix(inkTrans, 0.78, frameMask * 0.55);
      float sweep = exp(-pow(sin((uv.x * 1.05 + uv.y * 0.62 + tiltAngle * 1.05) * PI), 2.0) * 2.4);

      // Deepen the etched metallic base slightly (burnished satin, preserving true hues)
      col *= mix(1.0, 0.88, etchZone * 0.55);

      // Smooth bronze-gold / cool-silver satin sheen tinted by the card's own pigment
      vec3 champSpark = vec3(1.00, 0.90, 0.68);
      vec3 silverSpark = vec3(0.86, 0.91, 0.98);
      vec3 etchTint = mix(champSpark, silverSpark, 0.38 + 0.28 * sin(uv.x * 3.2 + tiltAngle));
      vec3 pigmentSheen = mix(albedo * 1.18 + 0.10, etchTint, 0.48);

      float aniso = anisoSpec(N, T, B, V, L1, 0.18, 0.34) * 0.15 + ggxSpec(N, V, L2, 0.24) * 0.10;
      float specCoat = clearcoatReflect(N, V, L1, L2, 0.22);

      // Two aliasing-safe, high-threshold micro-glitter layers along the specular sweep
      vec3 sp1 = microFlakeSparkle(aspUv, N0, T, B, H1, H2, 115.0, 0.76, 110.0);
      vec3 sp2 = microFlakeSparkle(aspUv + vec2(0.19, 0.31), N0, T, B, H1, H3, 185.0, 0.82, 135.0);

      col += pigmentSheen * etchZone * (0.06 + 0.24 * sweep) * fx;
      col += etchTint * aniso * etchZone * (0.65 + 0.55 * sweep) * fx;
      col += etchTint * edgeMag * etchZone * (0.10 + 0.16 * sweep) * fx;
      col += mix(champSpark, silverSpark, 0.45) * (sp1 * 0.34 + sp2 * 0.28) * etchZone * (0.28 + 0.72 * sweep) * fx;
      col += vec3(0.98, 0.96, 0.90) * specCoat * 0.18 * innerCard;
      col += champSpark * rimBevel * (0.34 + 0.30 * sweep) * fx;
    }

    // =========================================================================
    // 3: GALAXY FOIL - True 3-Layer 3D Tilt-Parallax Starfield + Ringed Cosmic Bokeh + Star Glints!
    // =========================================================================
    else if (uFinish == 3) {
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.20) + B * (sobelXY.y * 0.20));
      float gz = foilRegion;
      float wave = exp(-pow(sin((uv.x * 0.82 + uv.y * 0.52 + tiltAngle * 0.85) * PI), 2.0) * 2.2);

      col *= mix(1.0, 0.82, gz * 0.55);

      vec2 viewShift = vec2(dot(V, T), dot(V, B));
      vec2 uvFar  = aspUv - viewShift * 0.042;
      vec2 uvMid  = aspUv - viewShift * 0.022;
      vec2 uvNear = aspUv - viewShift * 0.008;

      float neb = fbm(uvFar * 3.8 + vec2(tiltAngle * 0.25, -tiltAngle * 0.18));
      vec3 nebCol = airyThinFilm(460.0 + neb * 480.0 + tiltAngle * 320.0, 0.95);
      col += nebCol * smoothstep(0.32, 0.78, neb) * gz * (0.12 + 0.24 * wave) * fx;

      vec3 cosmos = vec3(0.0);
      vec2 oGrid = uvMid * 5.2;
      vec2 oId = floor(oGrid);
      vec2 oF = fract(oGrid) - 0.5;
      for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
          vec2 nb = oId + vec2(float(i), float(j));
          vec3 h = hash32(nb + 13.7);
          if (h.z > 0.36) {
            vec2 d = oF - (vec2(float(i), float(j)) + (h.xy - 0.5) * 0.54);
            float dist = length(d);
            float rad = 0.14 + fract(h.x * 11.3) * 0.18;
            float disc = smoothstep(rad, rad * 0.15, dist);
            float rim = smoothstep(rad * 0.14, 0.0, abs(dist - rad * 0.86));
            float ring = 0.0;
            if (h.z > 0.62) {
              float ang = (h.x - 0.5) * 2.4;
              vec2 rd = mat2(cos(ang), -sin(ang), sin(ang), cos(ang)) * d;
              rd.y *= 3.1;
              ring = smoothstep(0.028, 0.0, abs(length(rd) - rad * 1.48));
            }
            vec3 orbCol = airyThinFilm(420.0 + h.z * 680.0 + tiltAngle * 380.0, 0.98);
            float wake = 0.30 + 0.82 * smoothstep(0.10, 0.95, wave * (0.8 + 0.45 * h.x));
            cosmos += orbCol * (disc * 0.36 + rim * 0.78 + ring * 0.95) * wake;
          }
        }
      }

      vec3 starsFar = microFlakeSparkle(uvFar, N0, T, B, H1, H2, 48.0, 0.64, 24.0);
      vec3 starsNear = microFlakeSparkle(uvNear, N0, T, B, H1, H2, 26.0, 0.68, 30.0);
      cosmos += mix(vec3(0.88, 0.96, 1.0), nebCol, 0.45) * (starsFar * 0.95 + starsNear * 1.35);

      col += cosmos * gz * 0.88 * fx;
      col += vec3(0.95, 0.98, 1.0) * clearcoatReflect(N, V, L1, L2, 0.10) * 0.42 * innerCard;
      col += mix(vec3(0.70, 0.88, 1.0), nebCol, 0.5) * rimBevel * (0.5 + 0.4 * wave) * fx;
    }

    // =========================================================================
    // 4: SURGE FOIL (REWORKED v3!) - Bold High-Contrast Liquid-Chrome S-Waves + Airy Prism!
    // =========================================================================
    else if (uFinish == 4) {
      float cR = 0.788, sR = 0.616;
      vec2 rUv = mat2(cR, -sR, sR, cR) * (aspUv - vec2(0.5, 0.698));
      float tiltRoll = tiltAngle * 4.6 + ndv * 2.9;
      float sCurve = 1.68 * sin(rUv.y * 6.8 + 0.52 * cos(rUv.x * 4.8));
      float wavePhase1 = rUv.x * 23.0 + sCurve + tiltRoll;
      float wavePhase2 = rUv.x * 46.0 + sCurve * 1.92 - tiltRoll * 0.48;
      float sin1 = sin(wavePhase1);
      float cos1 = cos(wavePhase1);
      float ridge1 = pow(0.5 + 0.5 * sin1, 3.8);
      float ridgeSharp = pow(0.5 + 0.5 * sin1, 11.0);
      float ridge2 = pow(0.5 + 0.5 * sin(wavePhase2), 5.2) * 0.44;
      float valley = pow(0.5 - 0.5 * sin1, 1.8);

      float lightEnvelope = 0.48 + 0.52 * exp(-pow(sin((uv.x * 0.85 + uv.y * 0.52 + tiltAngle * 0.58) * PI), 2.0) * 2.0);
      vec2 nWave = mat2(cR, sR, -sR, cR) * vec2(cos1 * 0.40, cos1 * 1.68 * cos(rUv.y * 6.8) * 0.15);
      vec3 N = normalize(N0 + T * (nWave.x + sobelXY.x * 0.24) + B * (nWave.y + sobelXY.y * 0.24));

      float surgeZone = clamp(artMask * 1.04 + frameMask * 1.12, 0.0, 1.0) * innerPlayfield;
      surgeZone *= (1.0 - textProtect * 0.90) * (1.0 - inkProtect * 0.98);

      vec3 prism = airyThinFilm(400.0 + wavePhase1 * 48.0 + rUv.y * 280.0 + tiltAngle * 320.0, 0.96);
      vec3 liquidChrome = vec3(0.90, 0.96, 1.0);
      vec3 liquidBand = mix(liquidChrome, prism, 0.68);
      float spec1 = ggxSpec(N, V, L1, 0.12);
      float spec2 = ggxSpec(N, V, L2, 0.16);

      // Bold liquid-chrome valley-to-crest contrast that made Surge pop, upgraded with Airy optics!
      col *= mix(1.0, 0.68 + 0.36 * ridge1, surgeZone * clamp(fx * 0.65, 0.0, 0.84));
      float grateShimmer = 0.78 + 0.44 * grate.x;
      vec3 artTint = mix(vec3(1.0), albedo * 1.24 + 0.38, artMask * 0.36);
      vec3 surgeCol = liquidBand * artTint * (ridge1 * 0.74 + ridge2 * 0.46) * lightEnvelope * grateShimmer;
      surgeCol += mix(vec3(0.99, 0.99, 1.0), prism, 0.22) * ridgeSharp * 0.72 * lightEnvelope;
      surgeCol += liquidBand * (spec1 * 0.34 + spec2 * 0.22);
      surgeCol += mix(vec3(1.0), prism, 0.45) * edgeMag * (0.20 + 0.46 * ridge1);
      surgeCol += vec3(0.02, 0.10, 0.24) * valley * 0.14;

      col += surgeCol * surgeZone * 0.84 * fx;
      col += vec3(0.96, 0.99, 1.0) * clearcoatReflect(N, V, L1, L2, 0.09) * 0.38 * innerCard;
      col += mix(liquidChrome, prism, 0.45) * rimBevel * (0.58 + 0.44 * lightEnvelope) * fx;
    }

    // =========================================================================
    // 5: FRACTURED FOIL - Razor-Sharp Dual-Scale Voronoi Dichroic Crystal Shards
    // =========================================================================
    else if (uFinish == 5) {
      vec4 v1 = voronoiFacet(aspUv * 7.8 + vec2(2.3, 1.7));
      vec3 h1 = hash32(v1.xy + 19.4);
      vec4 v2 = voronoiFacet(aspUv * 17.5 + vec2(11.1, 6.4));
      vec3 h2 = hash32(v2.xy + 73.1);

      vec3 fN1 = normalize(N0 + T * ((h1.x - 0.5) * 1.55 + sobelXY.x * 0.16) + B * ((h1.y - 0.5) * 1.55 + sobelXY.y * 0.16));
      vec3 fN2 = normalize(N0 + T * ((h2.x - 0.5) * 1.65) + B * ((h2.y - 0.5) * 1.65));

      float fl1 = pow(max(dot(fN1, H1), 0.0), 46.0) * 2.4 + pow(max(dot(fN1, H2), 0.0), 48.0) * 1.45;
      float fl2 = pow(max(dot(fN2, H1), 0.0), 62.0) * 2.2 + pow(max(dot(fN2, H3), 0.0), 56.0) * 1.35;
      fl1 = smoothstep(0.14, 1.25, fl1) * min(fl1, 1.55);
      fl2 = smoothstep(0.18, 1.15, fl2) * min(fl2, 1.40);

      vec3 c1 = airyThinFilm(360.0 + h1.z * 780.0 + tiltAngle * 420.0 + dot(fN1, V) * 260.0, 0.98);
      vec3 c2 = airyThinFilm(420.0 + h2.z * 720.0 - tiltAngle * 380.0, 0.94);
      float seam = smoothstep(0.024, 0.0, v1.z) * (0.28 + 0.85 * clamp(fl1, 0.0, 1.0))
                 + smoothstep(0.020, 0.0, v2.z) * 0.22;

      float sz = foilRegion;
      float facetLight = 0.88 + 0.22 * clamp(dot(fN1, L1), 0.0, 1.0);
      col *= mix(1.0, facetLight, sz * 0.50);
      col += c1 * mix(vec3(0.95), albedo * 1.28 + 0.20, artMask * 0.65) * (0.04 + fl1 * 0.62) * sz * fx;
      col += mix(vec3(1.0), c1, 0.35) * pow(clamp(fl1 * 0.55, 0.0, 1.0), 2.8) * 0.52 * sz * fx;
      col += c2 * fl2 * 0.46 * step(0.45, h2.z) * sz * fx;
      col += mix(vec3(1.0), c1, 0.45) * seam * sz * 0.72 * fx;
      col += vec3(0.98, 0.99, 1.0) * clearcoatReflect(N0, V, L1, L2, 0.10) * 0.36 * innerCard;
      col += c1 * rimBevel * 0.68 * fx;
    }

    // =========================================================================
    // 6: HALO FOIL - Silky Concentric Liquid-Iridescent Interference Halos
    // =========================================================================
    else if (uFinish == 6) {
      vec2 hc = vec2(uHaloCenter.x, uHaloCenter.y * 1.396);
      vec2 rel = aspUv - hc;
      vec2 ell = vec2(rel.x * 1.12, rel.y * 0.88);
      float r = length(ell);
      float ang = atan(ell.y, ell.x);
      float swirl = 0.042 * sin(ang * 3.0 + r * 7.2) + 0.020 * cos(ang * 5.0 - r * 8.8);
      float rPh = (r + swirl) * 54.0 - tiltAngle * 5.0 - ndv * 3.6;
      float rCrest = pow(0.5 + 0.5 * sin(rPh), 3.4);
      float rPeak = pow(0.5 + 0.5 * sin(rPh), 11.0);
      vec2 rDir = normalize(ell + vec2(1e-4));
      vec3 N = normalize(N0 + T * (rDir.x * cos(rPh) * 0.28 + sobelXY.x * 0.28) + B * (rDir.y * cos(rPh) * 0.28 + sobelXY.y * 0.28));

      float hz = foilRegion;
      float lobe = 0.40 + 0.60 * exp(-pow(sin((uv.x * 0.80 - uv.y * 0.54 + tiltAngle * 0.62) * PI), 2.0) * 2.0);
      vec3 haloCol = airyThinFilm(380.0 + r * 720.0 + (1.0 - ndv) * 480.0 + tiltAngle * 340.0, 0.96);

      col *= mix(1.0, 0.82 + 0.16 * rCrest, hz * 0.55);
      col += haloCol * (rCrest * 0.56 + rPeak * 0.44) * lobe * hz * fx;
      col += mix(haloCol, vec3(1.0), 0.30) * (ggxSpec(N, V, L1, 0.11) * 0.28 + ggxSpec(N, V, L2, 0.16) * 0.16) * hz * fx;
      col += vec3(0.96, 1.0, 0.98) * clearcoatReflect(N, V, L1, L2, 0.08) * 0.48 * innerCard;
      col += haloCol * rimBevel * (0.55 + 0.45 * lobe) * fx;
    }

    // =========================================================================
    // 7: GILDED FOIL - 24k Embossed Art-Deco Gold Frame Relief & Guilloche
    // =========================================================================
    else if (uFinish == 7) {
      vec2 gUv = aspUv - vec2(0.5, 0.698);
      float gA = sin(gUv.x * 168.0 + gUv.y * 112.0 + 2.2 * sin(gUv.y * 26.0));
      float gB = sin(gUv.x * 168.0 - gUv.y * 112.0 + 2.2 * sin(gUv.x * 26.0));
      float gRidge = pow((gA * 0.5 + 0.5) * 0.55 + (gB * 0.5 + 0.5) * 0.45, 3.0);
      float frameBevel = smoothstep(0.05, 0.34, edgeMag) * frameMask;
      float brush = (vnoise(vec2(aspUv.x * 300.0, aspUv.y * 40.0)) - 0.5) * 0.05;
      vec2 nComb = mix(sobelXY * 0.24, sobelXY * 0.92 + vec2(brush, -brush * 0.4), frameMask);
      vec3 N = normalize(N0 + T * nComb.x + B * nComb.y);

      float goldMask = clamp(frameMask * 1.15 + frameBevel * 0.55, 0.0, 1.0) * innerPlayfield * (1.0 - textProtect * 0.92) * (1.0 - darkInk * 0.88);
      vec3 darkGold  = vec3(0.22, 0.11, 0.015);
      vec3 richGold  = vec3(0.88, 0.58, 0.10);
      vec3 brightGold = vec3(1.00, 0.82, 0.30);
      vec3 specGold  = vec3(1.00, 0.94, 0.66);

      float sweep = 0.5 + 0.5 * sin((uv.x * 1.45 + uv.y * 0.82 + tiltAngle * 1.25) * PI);
      float aSpec = anisoSpec(N, T, B, V, L1, 0.16, 0.38) * 0.24 + ggxSpec(N, V, L2, 0.20) * 0.22;
      vec3 gildedFrame = mix(darkGold, richGold, clamp(luma * 0.72 + 0.24, 0.0, 1.0)) * (0.58 + 0.68 * sweep);
      gildedFrame += brightGold * aSpec * 1.35 + specGold * frameBevel * (0.45 + 0.85 * pow(max(dot(N, H1), 0.0), 4.0));
      col = mix(col, gildedFrame, goldMask * 0.92);

      float artZone = artMask * (1.0 - goldMask * 0.82);
      float gWave = 0.24 + 0.76 * exp(-pow(sin((uv.x * 1.05 + uv.y * 0.62 + tiltAngle * 0.95) * PI), 2.0) * 2.4);
      col += mix(brightGold, specGold, 0.45) * gRidge * artZone * gWave * 0.30 * fx;
      col += specGold * edgeMag * artZone * (0.16 + 0.28 * gWave) * fx;
      col += vec3(1.0, 0.95, 0.80) * clearcoatReflect(N, V, L1, L2, 0.12) * 0.35 * innerCard;
      col += brightGold * rimBevel * (0.68 + 0.42 * sweep) * fx;
    }

    // =========================================================================
    // 8: NEON INK FOIL - Velvet Matte Obsidian + UV-Fluorescent Raised Ink Contours
    // =========================================================================
    else if (uFinish == 8) {
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.48) + B * (sobelXY.y * 0.48));
      float nz = foilRegion;
      vec3 neonHue = uNeonRainbow > 0.5
        ? airyThinFilm(380.0 + (uv.x * 520.0 + uv.y * 360.0 + tiltAngle * 420.0), 1.15)
        : uNeonColor;
      col *= mix(1.0, 0.30 + 0.42 * smoothstep(0.18, 0.85, luma), nz * 0.88);
      float inkMask = smoothstep(0.08, 0.48, edgeMag) + smoothstep(0.60, 0.94, luma) * 0.45;
      float sweep = 0.70 + 0.30 * sin((uv.x * 1.9 - uv.y * 1.3 + tiltAngle * 1.6) * PI);
      float coat = ggxSpec(N, V, L1, 0.14) * 0.34 + ggxSpec(N, V, L2, 0.20) * 0.18;

      col += neonHue * inkMask * nz * (0.95 + 0.48 * sweep) * fx;
      col += mix(neonHue, vec3(1.0), 0.45) * pow(clamp(edgeMag * 1.35, 0.0, 1.0), 2.4) * nz * 0.68 * fx;
      col += neonHue * coat * nz * 0.72 * fx;
      col += neonHue * rimBevel * (0.72 + 0.35 * sweep) * fx;
    }

    // =========================================================================
    // 9: PATTERN FOIL - Crisp Raised Spot-Varnish Watermarks (6 Official MTG Motifs)
    // =========================================================================
    else if (uFinish == 9) {
      vec2 patUv = (uPatternKind == 4) ? uv : (uPatternKind == 2 ? aspUv * 2.15 : aspUv * 1.85);
      vec4 ps = texture2D(uPatternTex, patUv);
      float motif = ps.a;
      vec2 pEps = vec2(0.0035, 0.0035);
      float mxR = texture2D(uPatternTex, patUv + vec2(pEps.x, 0.0)).a;
      float mxU = texture2D(uPatternTex, patUv + vec2(0.0, pEps.y)).a;
      vec2 pGrad = vec2(mxR - motif, mxU - motif) * 2.8;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.22 + pGrad.x * 0.34) + B * (sobelXY.y * 0.22 + pGrad.y * 0.34));

      float pz = foilRegion;
      float sweep = uv.x * 1.05 + uv.y * 0.70 + tiltAngle * 1.2;
      float band = 0.24 + 0.76 * exp(-pow(sin(sweep * PI), 2.0) * 2.2);
      vec3 iri = airyThinFilm(420.0 + sweep * 380.0 + (1.0 - ndv) * 320.0, 0.92);

      vec3 tint = (uPatternKind == 0) ? mix(vec3(0.88, 0.92, 0.98), petrolThinFilm(420.0 + sweep * 380.0), 0.55)
                : (uPatternKind == 1) ? mix(ps.rgb, iri, 0.36)
                : (uPatternKind == 2) ? mix(vec3(0.98, 0.72, 0.28), iri, 0.45)
                : (uPatternKind == 3) ? mix(vec3(1.00, 0.86, 0.30), iri, 0.25)
                : (uPatternKind == 4) ? mix(vec3(0.54, 0.28, 1.0), vec3(1.0, 0.66, 0.20), ps.r)
                : mix(vec3(1.00, 0.84, 0.32), vec3(1.0, 0.96, 0.80), ps.r);

      float varSpec = ggxSpec(N, V, L1, 0.11) * 0.52 + ggxSpec(N, V, L2, 0.18) * 0.24;
      col *= mix(1.0, 0.86 + 0.12 * motif, pz * 0.48);
      col += tint * pz * 0.10 * band * mix(vec3(1.0), albedo * 1.2 + 0.18, 0.55) * fx;
      col += tint * motif * pz * (0.22 + 0.58 * band) * fx;
      col += mix(tint, vec3(1.0), 0.35) * pz * varSpec * (0.20 + 1.10 * motif) * fx;
      col += tint * rimBevel * (0.50 + 0.40 * band) * fx;
    }

    // =========================================================================
    // 10: DOUBLE RAINBOW SERIALIZED - Dual Counter-Sweeping Airy Thin-Film + Plaque
    // =========================================================================
    else if (uFinish == 10) {
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.26 + grate.y * 0.06) + B * (sobelXY.y * 0.26 - grate.y * 0.05));
      float d1 = uv.x * 0.90 + uv.y * 0.54;
      float d2 = uv.x * 0.90 - uv.y * 0.54;
      vec3 r1 = airyThinFilm(360.0 + d1 * 720.0 + tiltAngle * 560.0 + (1.0 - ndv) * 400.0, 1.04);
      vec3 r2 = airyThinFilm(480.0 + d2 * 680.0 - tiltAngle * 520.0, 1.00);
      float b1 = exp(-pow(sin((d1 * 1.85 + tiltAngle * 1.15) * PI), 2.0) * 3.0);
      float b2 = exp(-pow(sin((d2 * 1.75 - tiltAngle * 1.05 + 0.3) * PI), 2.0) * 3.2);

      float dm = foilRegion * mix(inkTrans, 0.95, frameMask * 0.8);
      col *= mix(1.0, 0.82, dm * 0.55);
      vec3 prism = (r1 * (0.14 + 0.58 * b1) + r2 * (0.12 + 0.52 * b2)) * (0.74 + 0.50 * grate.x);
      col += prism * mix(vec3(0.92), albedo * 1.25 + 0.20, artMask * 0.58) * dm * fx;
      col += mix(r1, vec3(1.0), 0.28) * dm * (ggxSpec(N, V, L1, 0.13) * 0.30 + ggxSpec(N, V, L2, 0.20) * 0.18) * fx;
      col += vec3(1.0, 0.99, 0.96) * clearcoatReflect(N, V, L1, L2, 0.09) * 0.44 * innerCard;
      col += mix(vec3(1.0, 0.90, 0.55), r1, 0.45) * rimBevel * (0.58 + 0.42 * max(b1, b2)) * fx;
    }

    // =========================================================================
    // 11: CONFETTI FOIL - WOE / RVR Parallax Holographic Metallic Confetti
    // =========================================================================
    else if (uFinish == 11) {
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.20) + B * (sobelXY.y * 0.20));
      float cz = foilRegion;
      vec2 viewShift = vec2(dot(V, T), dot(V, B));
      vec3 confettiAccum = vec3(0.0);

      for (int layer = 0; layer < 3; layer++) {
        float fl = float(layer);
        float scale = (layer == 0) ? 14.0 : (layer == 1 ? 22.0 : 32.0);
        vec2 pUv = (aspUv - viewShift * (0.010 + fl * 0.012)) * scale + vec2(fl * 13.7, fl * 7.3);
        vec2 cid = floor(pUv);
        vec2 cf = fract(pUv) - 0.5;
        vec3 h = hash32(cid + fl * 41.3);
        if (h.z > 0.44) {
          float ang = h.x * TAU + tiltAngle * 0.18;
          vec2 rc = mat2(cos(ang), -sin(ang), sin(ang), cos(ang)) * (cf - (h.xy - 0.5) * 0.38);
          vec2 sz = vec2(0.16 + fract(h.x * 7.1) * 0.14, 0.08 + fract(h.y * 9.3) * 0.12);
          vec2 q = abs(rc) - sz;
          float shape = 1.0 - smoothstep(0.0, 0.035, max(q.x, q.y));
          if (shape > 0.01) {
            vec3 cN = normalize(N0 + T * ((h.x - 0.5) * 1.35) + B * ((h.y - 0.5) * 1.35));
            float flash = pow(max(dot(cN, H1), 0.0), 18.0) * 1.85 + pow(max(dot(cN, H2), 0.0), 16.0) * 1.15;
            float wake = 0.25 + 0.95 * smoothstep(0.08, 0.90, flash);
            vec3 chipCol = airyThinFilm(360.0 + h.z * 840.0 + tiltAngle * 520.0 + fl * 140.0, 1.05);
            confettiAccum += mix(chipCol, vec3(1.0), clamp(flash * 0.35, 0.0, 0.65)) * shape * wake * (0.75 - fl * 0.12);
          }
        }
      }

      vec3 baseIri = airyThinFilm(420.0 + (uv.x * 0.8 + uv.y * 0.5) * 520.0 + tiltAngle * 420.0, 0.88);
      col += baseIri * cz * 0.14 * fx;
      col += confettiAccum * cz * 0.92 * fx;
      col += vec3(0.98, 0.99, 1.0) * clearcoatReflect(N, V, L1, L2, 0.09) * 0.45 * innerCard;
      col += baseIri * rimBevel * 0.62 * fx;
    }

    // =========================================================================
    // 12: OIL SLICK RAISED FOIL - Phyrexia Compleat Pitch-Obsidian Petrol Gloss
    // =========================================================================
    else if (uFinish == 12) {
      float oilTurb = fbm(aspUv * 4.6 + vec2(tiltAngle * 0.22, -tiltAngle * 0.16));
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.62 + (oilTurb - 0.5) * 0.18) + B * (sobelXY.y * 0.62 - (oilTurb - 0.5) * 0.18));
      float oz = foilRegion;
      col *= mix(1.0, 0.26 + 0.48 * smoothstep(0.16, 0.86, luma), oz * 0.88);

      float raisedInk = smoothstep(0.08, 0.44, edgeMag) * 0.95 + smoothstep(0.55, 0.92, luma) * 0.35;
      float opd = 320.0 + oilTurb * 560.0 + (1.0 - ndv) * 620.0 + tiltAngle * 420.0 + edgeMag * 220.0;
      vec3 petrol = petrolThinFilm(opd);

      float wetCoat = ggxSpec(N, V, L1, 0.08) * 0.48 + ggxSpec(N, V, L2, 0.12) * 0.28 + ggxSpec(N, V, L3, 0.15) * 0.16;
      col += petrol * raisedInk * oz * (0.48 + 0.62 * fresnel) * fx;
      col += mix(petrol, vec3(0.90, 0.98, 1.0), 0.22) * wetCoat * (0.35 + 0.85 * raisedInk) * oz * fx;
      col += petrol * clearcoatReflect(N, V, L1, L2, 0.06) * 0.65 * innerCard;
      col += petrol * rimBevel * (0.70 + 0.40 * fresnel) * fx;
    }

    // =========================================================================
    // 13: TEXTURED FOIL - Sculpted Topographical Contour Grooves
    // =========================================================================
    else if (uFinish == 13) {
      float topo = fbm(aspUv * 3.4) * 1.45 + length(aspUv - vec2(0.5, 0.72)) * 1.65;
      float groovePh = topo * 62.0;
      float grooveRidge = pow(0.5 + 0.5 * sin(groovePh), 2.8);
      float gx = (fbm((aspUv + vec2(0.004, 0.0)) * 3.4) - fbm((aspUv - vec2(0.004, 0.0)) * 3.4)) * 18.0 + (aspUv.x - 0.5) * 1.4;
      float gy = (fbm((aspUv + vec2(0.0, 0.004)) * 3.4) - fbm((aspUv - vec2(0.0, 0.004)) * 3.4)) * 18.0 + (aspUv.y - 0.72) * 1.4;
      float slope = cos(groovePh) * 0.34;
      vec3 N = normalize(N0 + T * (gx * slope + sobelXY.x * 0.30) + B * (gy * slope + sobelXY.y * 0.30));

      float tz = foilRegion;
      float sweep = exp(-pow(sin((uv.x * 0.95 + uv.y * 0.58 + tiltAngle * 1.05) * PI), 2.0) * 2.4);
      vec3 iri = airyThinFilm(380.0 + topo * 420.0 + tiltAngle * 460.0 + (1.0 - ndv) * 320.0, 0.96);
      float gSpec = ggxSpec(N, V, L1, 0.16) * 0.36 + ggxSpec(N, V, L2, 0.22) * 0.20;

      col *= mix(1.0, 0.86 + 0.14 * grooveRidge, tz * 0.50);
      col += iri * mix(vec3(1.0), albedo * 1.2 + 0.24, artMask * 0.52) * (0.14 + 0.54 * grooveRidge) * (0.35 + 0.65 * sweep) * tz * fx;
      col += mix(iri, vec3(1.0), 0.35) * gSpec * (0.45 + 0.75 * grooveRidge) * tz * fx;
      col += iri * rimBevel * (0.55 + 0.45 * sweep) * fx;
    }

    // =========================================================================
    // 14: RAISED FOIL - Matte Velvet Art + Thick 3D Raised 24k Gold Ink
    // =========================================================================
    else if (uFinish == 14) {
      float raisedMask = clamp(smoothstep(0.12, 0.44, edgeMag) * 1.25 + frameMask * 0.90, 0.0, 1.0) * innerPlayfield;
      raisedMask *= (1.0 - textProtect * 0.92) * (1.0 - inkProtect * 0.98);
      vec3 N_art = normalize(N0 + T * (paperGrain * 0.025) + B * (-paperGrain * 0.025));
      vec3 N_gold = normalize(N0 + T * (sobelXY.x * 1.05) + B * (sobelXY.y * 1.05));

      vec3 gold24k = vec3(1.00, 0.80, 0.26);
      vec3 goldSpec = vec3(1.00, 0.95, 0.72);
      float sweep = 0.45 + 0.55 * sin((uv.x * 1.4 + uv.y * 0.85 + tiltAngle * 1.35) * PI);
      float gSpec = ggxSpec(N_gold, V, L1, 0.11) * 0.58 + ggxSpec(N_gold, V, L2, 0.16) * 0.32;

      col += vec3(1.0, 0.97, 0.92) * ggxSpec(N_art, V, L1, 0.62) * 0.045 * (1.0 - raisedMask);
      vec3 goldCol = gold24k * (0.62 + 0.65 * sweep) + goldSpec * gSpec * 1.35;
      col = mix(col, mix(col * 0.45, goldCol, 0.86), raisedMask * clamp(0.75 + 0.22 * fx, 0.0, 0.95));
      col += goldSpec * pow(clamp(edgeMag * 1.3, 0.0, 1.0), 2.0) * raisedMask * 0.42 * fx;
      col += gold24k * rimBevel * (0.72 + 0.35 * sweep) * fx;
    }

    // =========================================================================
    // 15: RIPPLE FOIL - MH3 Multi-Center Liquid Water Ripples
    // =========================================================================
    else if (uFinish == 15) {
      vec2 cA = vec2(0.32, 0.92);
      vec2 cB = vec2(0.74, 0.52);
      float dA = length(aspUv - cA);
      float dB = length(aspUv - cB);
      float wA = sin(dA * 48.0 - tiltAngle * 5.2 - ndv * 3.0);
      float wB = sin(dB * 44.0 + tiltAngle * 4.4 - ndv * 2.4);
      float rip = 0.5 + 0.5 * (wA * 0.62 + wB * 0.38);
      float crest = pow(rip, 3.4);
      float peak = pow(rip, 10.0);

      vec2 dirA = normalize(aspUv - cA + vec2(1e-4));
      vec2 dirB = normalize(aspUv - cB + vec2(1e-4));
      vec2 rGrad = dirA * cos(dA * 48.0 - tiltAngle * 5.2) * 0.24 + dirB * cos(dB * 44.0 + tiltAngle * 4.4) * 0.16;
      vec3 N = normalize(N0 + T * (rGrad.x + sobelXY.x * 0.22) + B * (rGrad.y + sobelXY.y * 0.22));

      float rz = foilRegion;
      vec3 aquaPrism = mix(vec3(0.76, 0.94, 1.0), airyThinFilm(400.0 + (dA + dB) * 480.0 + tiltAngle * 400.0, 0.90), 0.66);
      float rSpec = ggxSpec(N, V, L1, 0.12) * 0.36 + ggxSpec(N, V, L2, 0.18) * 0.22;

      col *= mix(1.0, 0.85 + 0.15 * crest, rz * 0.52);
      col += aquaPrism * mix(vec3(1.0), albedo * 1.18 + 0.28, artMask * 0.45) * (crest * 0.50 + peak * 0.42) * rz * fx;
      col += mix(vec3(1.0), aquaPrism, 0.35) * rSpec * rz * fx;
      col += vec3(0.95, 0.99, 1.0) * clearcoatReflect(N, V, L1, L2, 0.08) * 0.46 * innerCard;
      col += aquaPrism * rimBevel * 0.65 * fx;
    }

    // =========================================================================
    // 16: FIRST-PLACE GOLD FOIL (REWORKED v3!) - Mirror-Polished 24k Gold Frame + Crisp Art + Liquid Gold Sweep!
    // =========================================================================
    else if (uFinish == 16) {
      // Real Aetherdrift First-Place Foil: Mirror-bright 24k trophy-gold border & frame + crisp high-contrast art
      // with a blazing sweeping mirror-gold specular band (ZERO muddy yellow wash!)
      float brush = (vnoise(vec2(aspUv.x * 320.0, aspUv.y * 24.0)) - 0.5) * 0.04;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.42 + brush) + B * (sobelXY.y * 0.42 - brush * 0.4));

      float sweepDiag = uv.x * 1.15 + uv.y * 0.72 + tiltAngle * 1.30;
      float goldBand = exp(-pow(sin(sweepDiag * PI), 2.0) * 3.4);
      float sharpBand = exp(-pow(sin((sweepDiag + 0.08) * PI), 2.0) * 11.0);

      vec3 deepGold   = vec3(0.28, 0.15, 0.02);
      vec3 trophyGold = vec3(0.98, 0.74, 0.16);
      vec3 mirrorGold = vec3(1.00, 0.95, 0.62);

      // Transform OUTER BORDER + INNER FRAME into mirror-polished 24k gold bullion!
      float goldBorderMask = clamp(outerBorder * 0.92 + frameMask * 1.05, 0.0, 1.0) * (1.0 - textProtect * 0.94) * (1.0 - inkProtect * 0.96);
      float bSpec = anisoSpec(N, T, B, V, L1, 0.11, 0.28) * 0.32 + ggxSpec(N, V, L2, 0.14) * 0.26;
      vec3 bullion = mix(deepGold, trophyGold, 0.35 + 0.65 * goldBand) + mirrorGold * (sharpBand * 0.65 + bSpec * 1.15);
      col = mix(col, bullion, goldBorderMask * 0.88);

      // On the artwork itself: keep rich blacks & vivid art, sweep a liquid-gold metallic reflection across highlights!
      float artZone = artMask * (1.0 - textProtect * 0.92);
      float artReflect = smoothstep(0.06, 0.68, luma);
      col += mix(trophyGold, mirrorGold, 0.48) * (0.14 + 0.56 * goldBand) * artReflect * artZone * fx;
      col += mirrorGold * (sharpBand * 0.36 + bSpec * 0.45) * artZone * fx;
      col += mirrorGold * edgeMag * artZone * (0.22 + 0.45 * goldBand) * fx;
      col += mirrorGold * clearcoatReflect(N, V, L1, L2, 0.07) * 0.48 * innerCard;
      col += mirrorGold * rimBevel * (0.85 + 0.40 * goldBand) * fx;
    }

    // =========================================================================
    // 17: SILVER SCROLL / SILVER FOIL (REWORKED v3!) - Mirror-Brushed Sterling Silver Frame + Moonlight Specular!
    // =========================================================================
    else if (uFinish == 17) {
      // Real LOTR Silver Foil: Crisp vivid artwork paired with mirror-brushed sterling-silver/platinum frame
      // & icy moonlight anisotropic highlights (ZERO dull flat gray wash!)
      float brush = (vnoise(vec2(aspUv.x * 340.0, aspUv.y * 28.0)) - 0.5) * 0.05;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.40 + brush) + B * (sobelXY.y * 0.40 - brush * 0.4));

      float sweepDiag = uv.x * 1.12 + uv.y * 0.66 + tiltAngle * 1.25;
      float silverBand = exp(-pow(sin(sweepDiag * PI), 2.0) * 3.0);
      float sharpSilver = exp(-pow(sin((sweepDiag - 0.06) * PI), 2.0) * 10.0);

      vec3 steelDark   = vec3(0.22, 0.26, 0.34);
      vec3 sterling    = vec3(0.84, 0.90, 0.98);
      vec3 mirrorWhite = vec3(0.98, 0.99, 1.00);

      // Brushed sterling-silver metallic frame (preserves crisp black text!)
      float silverFrame = clamp(frameMask * 1.08 + outerBorder * 0.55, 0.0, 1.0) * (1.0 - textProtect * 0.94) * (1.0 - inkProtect * 0.98);
      float sSpec = anisoSpec(N, T, B, V, L1, 0.12, 0.32) * 0.28 + ggxSpec(N, V, L2, 0.16) * 0.24;
      vec3 chromeSilver = mix(steelDark, sterling, 0.32 + 0.68 * silverBand) + mirrorWhite * (sharpSilver * 0.58 + sSpec * 1.10);
      col = mix(col, chromeSilver, silverFrame * 0.84);

      // On artwork: keep colors rich & deep, add cool icy-platinum pearl sheen & sparkling silver contours!
      float artZone = artMask * (1.0 - textProtect * 0.92);
      vec3 icePearl = mix(sterling, airyThinFilm(440.0 + sweepDiag * 260.0, 0.38), 0.35);
      vec3 fineGlint = microFlakeSparkle(aspUv, N0, T, B, H1, H2, 250.0, 0.56, 90.0);
      col += icePearl * (0.12 + 0.44 * silverBand) * inkTrans * artZone * fx;
      col += mirrorWhite * (sSpec * 0.48 + edgeMag * (0.24 + 0.42 * silverBand) + fineGlint.x * 0.68) * artZone * fx;
      col += mirrorWhite * clearcoatReflect(N, V, L1, L2, 0.08) * 0.45 * innerCard;
      col += mirrorWhite * rimBevel * (0.80 + 0.40 * silverBand) * fx;
    }

    // Border-aware rim catchlight
    col += uBorderTint * outerBorder * ggxSpec(N0, V, L1, 0.34) * 0.08;

    // Authentic rare/mythic bottom oval holo stamp
    if (holoStamp > 0.04) {
      vec3 stampIri = airyThinFilm(380.0 + uv.x * 920.0 + tiltAngle * 520.0, 1.0);
      float stampSpec = ggxSpec(N0, V, L1, 0.12) * 0.82 + 0.52;
      col = mix(col, col * 0.22 + stampIri * stampSpec * 0.92, holoStamp * 0.90);
    }

    // =========================================================================
    // RESTRAINED FINISH-AWARE & HOVER-DRIVEN STAR-SPARKLE GLINTS
    // =========================================================================
    if (uFinish > 0 && uHasGlints > 0.5) {
      float hoverTilt = clamp(length(vec2(uTiltX, uTiltY)) * 1.35, 0.0, 1.0);
      float finishGlint = (uFinish == 3) ? mix(0.42, 0.84, uHover)
                        : (uFinish == 10 || uFinish == 11) ? mix(0.12, 0.48, uHover)
                        : (uHover * mix(0.08, 0.28, hoverTilt));
      if (finishGlint > 0.01) {
        vec3 glintAccum = vec3(0.0);
        float finishShift = float(uFinish) * 0.43;
        float glintScale = mix(0.82, 1.04, uStudioMode) * uEffectIntensity * finishGlint;
        float anglePhase = (uFinish == 3)
          ? (uTime * 0.72 + uLightSweep * 1.15 + uTiltX * 1.4)
          : (uLightSweep * 2.1 + uTiltX * 2.4 + uTiltY * 1.9 + uTime * 0.18);
        float peakPow = (uFinish == 3) ? 5.2 : 7.5;
        for (int k = 0; k < 6; k++) {
          float fk = float(k);
          float peak = pow(max(0.0, cos(anglePhase + fk * 1.12 - 1.40 + finishShift)), peakPow);
          if (peak > 0.045) {
            float gSize = (uFinish == 3) ? 0.068
                        : (uFinish == 10 || uFinish == 11) ? 0.056 : 0.046;
          vec3 gTint = vec3(1.0, 0.99, 0.96);
          if (uFinish == 1)       gTint = mix(vec3(1.0), airyThinFilm(380.0 + fk * 140.0 + tiltAngle * 320.0, 0.95), 0.42);
          else if (uFinish == 2)  gTint = vec3(1.0, 0.92, 0.72);
          else if (uFinish == 3)  gTint = mix(vec3(0.45, 0.95, 1.0), vec3(0.98, 0.58, 1.0), fract(fk * 0.43));
          else if (uFinish == 4)  gTint = mix(vec3(0.92, 0.98, 1.0), airyThinFilm(420.0 + fk * 130.0 + tiltAngle * 300.0, 0.92), 0.38);
          else if (uFinish == 5)  gTint = mix(vec3(1.0), airyThinFilm(360.0 + fk * 165.0 - tiltAngle * 360.0, 1.0), 0.50);
          else if (uFinish == 6)  gTint = mix(vec3(0.35, 0.98, 0.80), vec3(0.98, 0.76, 0.30), fract(fk * 0.51));
          else if (uFinish == 7)  gTint = vec3(1.0, 0.88, 0.42);
          else if (uFinish == 8)  gTint = uNeonRainbow > 0.5 ? airyThinFilm(400.0 + fk * 150.0 + tiltAngle * 380.0, 1.1) : uNeonColor;
          else if (uFinish == 9)  gTint = mix(vec3(1.0, 0.96, 0.86), airyThinFilm(420.0 + fk * 120.0 + tiltAngle * 280.0, 0.9), 0.45);
          else if (uFinish == 10) gTint = mix(vec3(1.0), airyThinFilm(360.0 + fk * 180.0 + tiltAngle * 420.0, 1.05), 0.58);
          else if (uFinish == 11) gTint = mix(vec3(1.0), airyThinFilm(380.0 + fk * 190.0 + tiltAngle * 440.0, 1.08), 0.62);
          else if (uFinish == 12) gTint = petrolThinFilm(360.0 + fk * 150.0 + tiltAngle * 320.0);
          else if (uFinish == 13) gTint = mix(vec3(1.0), airyThinFilm(400.0 + fk * 155.0 + tiltAngle * 340.0, 0.95), 0.48);
          else if (uFinish == 14) gTint = vec3(1.0, 0.88, 0.40);
          else if (uFinish == 15) gTint = mix(vec3(0.74, 0.96, 1.0), airyThinFilm(420.0 + fk * 130.0 + tiltAngle * 300.0, 0.88), 0.45);
          else if (uFinish == 16) gTint = vec3(1.0, 0.92, 0.48);
          else if (uFinish == 17) gTint = vec3(0.92, 0.97, 1.0);
            glintAccum += starGlintChromatic(uv, uAnchors[k], gSize, peak, gTint) * glintScale;
          }
        }
        col += glintAccum;
      }
    }

    // Protected Serialized Plaque
    if (uHasSerial > 0.5) {
      float smx = smoothstep(0.086, 0.094, uv.x) * (1.0 - smoothstep(0.406, 0.414, uv.x));
      float smy = smoothstep(0.496, 0.504, uv.y) * (1.0 - smoothstep(0.562, 0.570, uv.y));
      float serialMask = smx * smy;
      if (serialMask > 0.001) {
        float plaqueGold = smoothstep(0.28, 0.68, luma);
        float plaqueSpec = ggxSpec(N0, V, L1, 0.13) * 0.58 + 0.18;
        vec3 plaqueCol = albedo + vec3(1.0, 0.88, 0.46) * plaqueGold * plaqueSpec;
        col = mix(col, plaqueCol, serialMask);
      }
    }

    col = col / (1.0 + max(col - 1.18, 0.0) * 0.38);
    gl_FragColor = vec4(col, 1.0);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }
`;

function smoothstep(e0: number, e1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - e0) / (e1 - e0)));
  return t * t * (3 - 2 * t);
}

function rectMask(
  u: number,
  vTop: number,
  u0: number,
  u1: number,
  v0: number,
  v1: number,
  feather: number,
): number {
  const mx =
    smoothstep(u0 - feather, u0 + feather, u) *
    (1 - smoothstep(u1 - feather, u1 + feather, u));
  const my =
    smoothstep(v0 - feather, v0 + feather, vTop) *
    (1 - smoothstep(v1 - feather, v1 + feather, vTop));
  return mx * my;
}

function createCardGeometry(squareCorners = false): THREE.ShapeGeometry {
  const hw = CARD_W * 0.5;
  const hh = CARD_H * 0.5;
  const shape = new THREE.Shape();
  if (squareCorners) {
    shape.moveTo(-hw, -hh);
    shape.lineTo(hw, -hh);
    shape.lineTo(hw, hh);
    shape.lineTo(-hw, hh);
    shape.closePath();
  } else {
    const r = CORNER_R;
    shape.moveTo(-hw + r, -hh);
    shape.lineTo(hw - r, -hh);
    shape.quadraticCurveTo(hw, -hh, hw, -hh + r);
    shape.lineTo(hw, hh - r);
    shape.quadraticCurveTo(hw, hh, hw - r, hh);
    shape.lineTo(-hw + r, hh);
    shape.quadraticCurveTo(-hw, hh, -hw, hh - r);
    shape.lineTo(-hw, -hh + r);
    shape.quadraticCurveTo(-hw, -hh, -hw + r, -hh);
  }

  const geo = new THREE.ShapeGeometry(shape, squareCorners ? 1 : 10);
  const pos = geo.attributes.position;
  if (pos) {
    const uvs = new Float32Array(pos.count * 2);
    for (let i = 0; i < pos.count; i += 1) {
      uvs[i * 2] = (pos.getX(i) + hw) / CARD_W;
      uvs[i * 2 + 1] = (pos.getY(i) + hh) / CARD_H;
    }
    geo.setAttribute("uv", new THREE.BufferAttribute(uvs, 2));
  }
  return geo;
}

type BakedCardMaps = {
  cardTex: THREE.CanvasTexture;
  maskTex: THREE.DataTexture;
  normalTex: THREE.DataTexture;
};

function drawSerialPlaque(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  serialNumber: string,
): void {
  // Lower-left corner of the artwork box (UV x: 0.09..0.41, y_top: 0.434..0.500 -> WebGL uv.y: 0.500..0.566)
  const pw = Math.round(w * 0.32);
  const ph = Math.round(h * 0.064);
  const px = Math.round(w * 0.09);
  const py = Math.round(h * 0.434);
  const r = Math.round(ph * 0.16);

  ctx.save();
  // Drop shadow behind plaque for crisp elevation
  ctx.shadowColor = "rgba(0, 0, 0, 0.85)";
  ctx.shadowBlur = Math.round(w * 0.018);
  ctx.beginPath();
  ctx.roundRect(px, py, pw, ph, r);
  ctx.fillStyle = "#06070a";
  ctx.fill();
  ctx.shadowBlur = 0;

  // Metallic 24k gold double-bevel rim
  const rimGrad = ctx.createLinearGradient(px, py, px + pw, py + ph);
  rimGrad.addColorStop(0, "#fff6cf");
  rimGrad.addColorStop(0.45, "#f0bf4c");
  rimGrad.addColorStop(1, "#9f6c18");
  ctx.strokeStyle = rimGrad;
  ctx.lineWidth = Math.max(3, Math.round(w * 0.007));
  ctx.stroke();

  ctx.fillStyle = "#ffe9a8";
  ctx.font = `800 ${Math.round(ph * 0.58)}px "JetBrains Mono", ui-monospace, monospace`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(serialNumber, px + pw / 2, py + ph / 2 + 1, pw - 14);
  ctx.restore();
}

/**
 * Procedurally bake a seamless 512x512 RGBA pattern texture for any of the 6
 * official Magic: The Gathering pattern-stamped foil treatments.
 * Alpha encodes glyph emboss height; RGB encodes optional per-glyph tint (e.g. WUBRG).
 */
function createPatternFoilTexture(kind: PatternFoilKind): THREE.CanvasTexture {
  const size = 512;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    ctx.clearRect(0, 0, size, size);

    if (kind === "step_and_compleat") {
      // Authentic Phyrexia: All Will Be One diagonal-staggered Phyrexian Phi lattice
      const cols = 4;
      const rows = 4;
      const stepX = size / cols;
      const stepY = size / rows;
      ctx.strokeStyle = "#ffffff";
      ctx.fillStyle = "#ffffff";
      ctx.lineCap = "round";
      for (let r = -1; r <= rows; r += 1) {
        for (let c = -1; c <= cols; c += 1) {
          const cx = (c + (r % 2 === 0 ? 0.25 : 0.75)) * stepX;
          const cy = (r + 0.5) * stepY;
          const rad = stepX * 0.22;
          ctx.save();
          ctx.translate(cx, cy);
          // Outer Phyrexian ring
          ctx.lineWidth = stepX * 0.055;
          ctx.beginPath();
          ctx.arc(0, 0, rad, 0, Math.PI * 2);
          ctx.stroke();
          // Vertical Phyrexian tapered spine cutting cleanly through the ring
          ctx.beginPath();
          ctx.moveTo(0, -rad * 1.72);
          ctx.lineTo(rad * 0.22, -rad * 1.25);
          ctx.lineTo(rad * 0.17, rad * 1.25);
          ctx.lineTo(0, rad * 1.72);
          ctx.lineTo(-rad * 0.17, rad * 1.25);
          ctx.lineTo(-rad * 0.22, -rad * 1.25);
          ctx.closePath();
          ctx.fill();
          ctx.restore();
        }
      }
    } else if (kind === "mana_foil") {
      // Authentic Foundations Mana Foil: diagonal-staggered WUBRG 5-Mana Silhouettes
      const cols = 5;
      const rows = 5;
      const stepX = size / cols;
      const stepY = size / rows;
      const WUBRG_COLORS = [
        "#fff5c2", // W Sun
        "#68c8ff", // U Water Drop
        "#c896ff", // B Skull
        "#ff7652", // R Flame
        "#6ee68a", // G Tree
      ] as const;

      const drawManaGlyph = (idx: number, rad: number): void => {
        ctx.fillStyle = WUBRG_COLORS[idx]!;
        ctx.strokeStyle = WUBRG_COLORS[idx]!;
        if (idx === 0) {
          // White Sunburst (core disc + 8 rays)
          ctx.beginPath();
          ctx.arc(0, 0, rad * 0.42, 0, Math.PI * 2);
          ctx.fill();
          for (let k = 0; k < 8; k += 1) {
            const a = (k * Math.PI) / 4;
            ctx.beginPath();
            ctx.moveTo(Math.cos(a - 0.18) * rad * 0.56, Math.sin(a - 0.18) * rad * 0.56);
            ctx.lineTo(Math.cos(a) * rad * 1.05, Math.sin(a) * rad * 1.05);
            ctx.lineTo(Math.cos(a + 0.18) * rad * 0.56, Math.sin(a + 0.18) * rad * 0.56);
            ctx.closePath();
            ctx.fill();
          }
        } else if (idx === 1) {
          // Blue Water Drop
          ctx.beginPath();
          ctx.moveTo(0, -rad * 1.05);
          ctx.bezierCurveTo(rad * 0.72, -rad * 0.15, rad * 0.78, rad * 0.85, 0, rad * 0.92);
          ctx.bezierCurveTo(-rad * 0.78, rad * 0.85, -rad * 0.72, -rad * 0.15, 0, -rad * 1.05);
          ctx.fill();
        } else if (idx === 2) {
          // Black Skull silhouette
          ctx.beginPath();
          ctx.arc(0, -rad * 0.14, rad * 0.68, Math.PI * 0.85, Math.PI * 2.15);
          ctx.lineTo(rad * 0.42, rad * 0.72);
          ctx.lineTo(-rad * 0.42, rad * 0.72);
          ctx.closePath();
          ctx.fill();
          ctx.globalCompositeOperation = "destination-out";
          ctx.beginPath();
          ctx.arc(-rad * 0.26, -rad * 0.08, rad * 0.18, 0, Math.PI * 2);
          ctx.arc(rad * 0.26, -rad * 0.08, rad * 0.18, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalCompositeOperation = "source-over";
        } else if (idx === 3) {
          // Red Flame
          ctx.beginPath();
          ctx.moveTo(rad * 0.15, -rad * 1.05);
          ctx.bezierCurveTo(rad * 0.92, -rad * 0.22, rad * 0.78, rad * 0.88, 0, rad * 0.92);
          ctx.bezierCurveTo(-rad * 0.82, rad * 0.85, -rad * 0.76, -rad * 0.05, -rad * 0.18, -rad * 0.48);
          ctx.bezierCurveTo(-rad * 0.12, -rad * 0.12, rad * 0.08, -rad * 0.42, rad * 0.15, -rad * 1.05);
          ctx.fill();
        } else {
          // Green Tree canopy + trunk
          ctx.beginPath();
          ctx.arc(0, -rad * 0.34, rad * 0.56, 0, Math.PI * 2);
          ctx.arc(-rad * 0.36, -rad * 0.04, rad * 0.36, 0, Math.PI * 2);
          ctx.arc(rad * 0.36, -rad * 0.04, rad * 0.36, 0, Math.PI * 2);
          ctx.fill();
          ctx.fillRect(-rad * 0.16, rad * 0.14, rad * 0.32, rad * 0.74);
        }
      };

      for (let r = 0; r < rows; r += 1) {
        for (let c = 0; c < cols; c += 1) {
          const cx = ((c + (r % 2) * 0.5) % cols) * stepX + stepX * 0.5;
          const cy = r * stepY + stepY * 0.5;
          const manaIdx = (c + r * 2) % 5;
          ctx.save();
          ctx.translate(cx, cy);
          drawManaGlyph(manaIdx, stepX * 0.32);
          ctx.restore();
        }
      }
    } else if (kind === "dragonscale") {
      // Tarkir: Dragonstorm overlapping scalloped dragon scales
      const cols = 6;
      const rows = 8;
      const stepX = size / cols;
      const stepY = size / rows;
      for (let r = -1; r <= rows + 1; r += 1) {
        for (let c = -1; c <= cols + 1; c += 1) {
          const cx = (c + (r % 2 === 0 ? 0 : 0.5)) * stepX;
          const cy = r * stepY;
          const rad = stepX * 0.54;
          const g = ctx.createRadialGradient(cx, cy - rad * 0.2, rad * 0.1, cx, cy, rad);
          g.addColorStop(0, "rgba(255, 224, 150, 0.25)");
          g.addColorStop(0.75, "rgba(255, 238, 190, 0.85)");
          g.addColorStop(1, "rgba(255, 255, 255, 1.0)");
          ctx.strokeStyle = g;
          ctx.lineWidth = stepX * 0.09;
          ctx.beginPath();
          ctx.arc(cx, cy, rad, Math.PI * 0.08, Math.PI * 0.92);
          ctx.stroke();
        }
      }
    } else if (kind === "chocobo_track") {
      // Final Fantasy diagonal alternating 3-toed Chocobo tracks
      const drawFoot = (x: number, y: number, angle: number, scale: number): void => {
        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(angle);
        ctx.fillStyle = "#ffe580";
        ctx.strokeStyle = "#ffe580";
        ctx.lineCap = "round";
        ctx.lineWidth = scale * 0.18;
        // Center toe + angled left/right toes + heel spur
        for (const [tx, ty] of [
          [0, -scale],
          [-scale * 0.72, -scale * 0.62],
          [scale * 0.72, -scale * 0.62],
          [0, scale * 0.58],
        ] as const) {
          ctx.beginPath();
          ctx.moveTo(0, 0);
          ctx.lineTo(tx, ty);
          ctx.stroke();
        }
        ctx.beginPath();
        ctx.arc(0, 0, scale * 0.22, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      };
      for (let i = 0; i < 6; i += 1) {
        const t = i / 6;
        const side = i % 2 === 0 ? -24 : 24;
        const x = ((t * size + side) % size + size) % size;
        const y = ((t * size - side * 0.7) % size + size) % size;
        drawFoot(x, y, -Math.PI * 0.25 + (i % 2 === 0 ? -0.14 : 0.14), 24);
        drawFoot((x + size * 0.5) % size, (y + size * 0.15) % size, -Math.PI * 0.25 + (i % 2 === 0 ? 0.14 : -0.14), 22);
      }
    } else if (kind === "singularity") {
      // Edge of Eternities gravitational-lens black-hole rings
      const cx = size * 0.5;
      const cy = size * 0.34;
      for (let i = 1; i <= 18; i += 1) {
        const rad = i * 16;
        const mix = Math.min(1, i / 18);
        ctx.strokeStyle = `rgba(${Math.round(mix * 255)}, ${Math.round(140 + mix * 80)}, ${Math.round(255 - mix * 180)}, ${0.22 + (1 - mix) * 0.72})`;
        ctx.lineWidth = i === 6 ? 7 : 3;
        ctx.beginPath();
        ctx.ellipse(cx, cy, rad * 1.12, rad * 0.82, -0.35, 0, Math.PI * 2);
        ctx.stroke();
      }
    } else {
      // Shattered Gold Vault filigree prism diamonds
      const step = size / 4;
      ctx.strokeStyle = "#ffe89a";
      for (let r = -1; r <= 4; r += 1) {
        for (let c = -1; c <= 4; c += 1) {
          const cx = c * step + step * 0.5;
          const cy = r * step + step * 0.5;
          ctx.lineWidth = 4;
          ctx.beginPath();
          ctx.moveTo(cx, cy - step * 0.46);
          ctx.lineTo(cx + step * 0.46, cy);
          ctx.lineTo(cx, cy + step * 0.46);
          ctx.lineTo(cx - step * 0.46, cy);
          ctx.closePath();
          ctx.stroke();
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(cx, cy - step * 0.22);
          ctx.lineTo(cx + step * 0.22, cy);
          ctx.lineTo(cx, cy + step * 0.22);
          ctx.lineTo(cx - step * 0.22, cy);
          ctx.closePath();
          ctx.stroke();
        }
      }
    }
  }

  const tex = new THREE.CanvasTexture(canvas);
  tex.wrapS = kind === "singularity" ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  tex.wrapT = kind === "singularity" ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  tex.minFilter = THREE.LinearMipmapLinearFilter;
  tex.magFilter = THREE.LinearFilter;
  tex.needsUpdate = true;
  return tex;
}

const sharedPatternTextures = new Map<PatternFoilKind, THREE.Texture>();

function getSharedPatternFoilTexture(kind: PatternFoilKind): THREE.Texture {
  const existing = sharedPatternTextures.get(kind);
  if (existing) return existing;
  const created = createPatternFoilTexture(kind);
  sharedPatternTextures.set(kind, created);
  return created;
}

interface BakedCpuMaps {
  albedoCanvas: HTMLCanvasElement;
  maskBytes: Uint8Array;
  normalBytes: Uint8Array;
  w: number;
  h: number;
}

const MAX_BAKED_CPU_CACHE = 32;
const bakedCpuCache = new Map<string, BakedCpuMaps>();

function buildTexturesFromCpuMaps(
  cpu: BakedCpuMaps,
  maxAnisotropy: number,
): BakedCardMaps {
  const cardTex = new THREE.CanvasTexture(cpu.albedoCanvas);
  // Keep raw sRGB bytes and linearize explicitly in FOIL_FRAGMENT_SHADER.
  cardTex.colorSpace = THREE.NoColorSpace;
  cardTex.anisotropy = Math.min(8, maxAnisotropy);
  cardTex.minFilter = THREE.LinearMipmapLinearFilter;
  cardTex.magFilter = THREE.LinearFilter;
  cardTex.needsUpdate = true;

  const maskTex = new THREE.DataTexture(cpu.maskBytes, cpu.w, cpu.h, THREE.RGBAFormat);
  maskTex.minFilter = THREE.LinearFilter;
  maskTex.magFilter = THREE.LinearFilter;
  maskTex.needsUpdate = true;

  const normalTex = new THREE.DataTexture(cpu.normalBytes, cpu.w, cpu.h, THREE.RGBAFormat);
  normalTex.minFilter = THREE.LinearFilter;
  normalTex.magFilter = THREE.LinearFilter;
  normalTex.needsUpdate = true;

  return { cardTex, maskTex, normalTex };
}

function buildCardTextures(
  img: HTMLImageElement,
  maxAnisotropy: number,
  borderColor: CardBorderColor,
  serialNumber: string | null | undefined,
  cacheKey?: string,
): BakedCardMaps {
  if (cacheKey) {
    const cached = bakedCpuCache.get(cacheKey);
    if (cached) {
      bakedCpuCache.delete(cacheKey);
      bakedCpuCache.set(cacheKey, cached);
      return buildTexturesFromCpuMaps(cached, maxAnisotropy);
    }
  }
  const srcW = img.naturalWidth || img.width;
  const srcH = img.naturalHeight || img.height;
  const scale = Math.min(1, 520 / Math.max(1, srcH));
  const w = Math.max(64, Math.round(srcW * scale));
  const h = Math.max(90, Math.round(srcH * scale));
  const borderFill = BORDER_FILL_HEX[borderColor];

  const albedoCanvas = document.createElement("canvas");
  albedoCanvas.width = srcW;
  albedoCanvas.height = srcH;
  const aCtx = albedoCanvas.getContext("2d", { willReadFrequently: true });
  if (aCtx) {
    aCtx.fillStyle = borderFill;
    aCtx.fillRect(0, 0, srcW, srcH);
    aCtx.drawImage(img, 0, 0, srcW, srcH);
    cleanCardCornerWedges(aCtx, srcW, srcH);
    if (borderColor !== "black" && borderColor !== "borderless") {
      // Paint a crisp printed outer frame in the requested border pigment (white/silver/gold)
      // so special borders remain visibly distinct even on standard black-bordered Scryfall scans.
      const strokeW = Math.max(8, Math.round(srcW * 0.036));
      aCtx.save();
      aCtx.strokeStyle = borderFill;
      aCtx.lineWidth = strokeW * 2;
      aCtx.strokeRect(0, 0, srcW, srcH);
      aCtx.restore();
    }
    if (serialNumber) {
      drawSerialPlaque(aCtx, srcW, srcH, serialNumber);
    }
  }
  const cardTex = new THREE.CanvasTexture(albedoCanvas);
  // Keep raw sRGB bytes and linearize explicitly in FOIL_FRAGMENT_SHADER.
  cardTex.colorSpace = THREE.NoColorSpace;
  cardTex.anisotropy = Math.min(maxAnisotropy, 8);
  cardTex.minFilter = THREE.LinearMipmapLinearFilter;
  cardTex.magFilter = THREE.LinearFilter;
  cardTex.needsUpdate = true;

  const work = document.createElement("canvas");
  work.width = w;
  work.height = h;
  const wCtx = work.getContext("2d", { willReadFrequently: true });
  if (!wCtx) throw new Error("2d context unavailable");
  // Downscale from already corner-cleaned albedoCanvas to avoid a redundant second corner pass.
  wCtx.drawImage(albedoCanvas, 0, 0, w, h);
  const src = wCtx.getImageData(0, 0, w, h).data;

  const lumaArr = new Float32Array(w * h);
  for (let i = 0; i < w * h; i += 1) {
    const idx = i * 4;
    lumaArr[i] =
      (0.2126 * (src[idx] ?? 0) +
        0.7152 * (src[idx + 1] ?? 0) +
        0.0722 * (src[idx + 2] ?? 0)) /
      255;
  }

  // Detect an actual printed M15+/UB holographic security stamp at bottom-center
  // by comparing the tight stamp band (v = 0.927..0.937) against its immediate
  // left and right flanking border segments on the same scanlines.
  // Plain commons/uncommons, pre-M15 borders, and light full-art bottoms have
  // uniform luma across center & flanks (diff ~0.00-0.03), whereas real printed
  // foil stamps form a bright metallic island centered between darker flanks
  // (center ~0.60, diff ~0.45-0.58).
  const boxMeanLuma = (u0: number, u1: number, v0: number, v1: number): number => {
    const x0 = Math.max(0, Math.floor(u0 * w));
    const x1 = Math.min(w - 1, Math.floor(u1 * w));
    const y0 = Math.max(0, Math.floor(v0 * h));
    const y1 = Math.min(h - 1, Math.floor(v1 * h));
    let sum = 0;
    let count = 0;
    for (let y = y0; y <= y1; y += 1) {
      for (let x = x0; x <= x1; x += 1) {
        sum += lumaArr[y * w + x] ?? 0;
        count += 1;
      }
    }
    return sum / Math.max(1, count);
  };
  const stampCenterLuma = boxMeanLuma(0.478, 0.522, 0.927, 0.937);
  const stampLeftFlankLuma = boxMeanLuma(0.39, 0.43, 0.927, 0.937);
  const stampRightFlankLuma = boxMeanLuma(0.57, 0.61, 0.927, 0.937);
  const hasHoloStamp =
    stampCenterLuma > 0.24 &&
    stampCenterLuma - stampLeftFlankLuma > 0.14 &&
    stampCenterLuma - stampRightFlankLuma > 0.14;

  const maskBytes = new Uint8Array(w * h * 4);
  const normalBytes = new Uint8Array(w * h * 4);

  for (let y = 0; y < h; y += 1) {
    const vTop = (y + 0.5) / h;
    const dstY = h - 1 - y;
    const ym1 = Math.max(0, y - 1);
    const yp1 = Math.min(h - 1, y + 1);

    for (let x = 0; x < w; x += 1) {
      const u = (x + 0.5) / w;
      const xm1 = Math.max(0, x - 1);
      const xp1 = Math.min(w - 1, x + 1);

      const tl = lumaArr[ym1 * w + xm1] ?? 0;
      const tc = lumaArr[ym1 * w + x] ?? 0;
      const tr = lumaArr[ym1 * w + xp1] ?? 0;
      const ml = lumaArr[y * w + xm1] ?? 0;
      const mc = lumaArr[y * w + x] ?? 0;
      const mr = lumaArr[y * w + xp1] ?? 0;
      const bl = lumaArr[yp1 * w + xm1] ?? 0;
      const bc = lumaArr[yp1 * w + x] ?? 0;
      const br = lumaArr[yp1 * w + xp1] ?? 0;

      const gx = -tl + tr - 2 * ml + 2 * mr - bl + br;
      const gy = -tl - 2 * tc - tr + bl + 2 * bc + br;
      const mag = Math.min(1, Math.sqrt(gx * gx + gy * gy) * 1.45);
      const nx = Math.max(-1, Math.min(1, gx * 1.65));
      const ny = Math.max(-1, Math.min(1, -gy * 1.65));
      const grain =
        (((x * 374761393 + y * 668265263) ^ (x * y)) >>> 0) / 4294967295;

      // Frame-agnostic physical foil sheet: real MTG foils laminate a single
      // continuous metallic layer across the entire card face without hardcoded
      // M15 art/rules-box cutouts (which leave ghost rectangles on borderless,
      // full-art land, Saga, Planeswalker, Split, and Showcase frames).
      // Ink luminance naturally attenuates foil in the fragment shader, while
      // high-contrast dark strokes (printed typography) get local protection.
      const innerFrameArea = rectMask(u, vTop, 0.006, 0.994, 0.006, 0.994, 0.006);
      const artM = innerFrameArea;
      const frameM = Math.min(1, innerFrameArea * (0.22 + mag * 0.65));
      const darkStroke = 1 - smoothstep(0.06, 0.24, mc);
      const sharpStroke = smoothstep(0.16, 0.42, mag);
      const textProtectM = darkStroke * sharpStroke;

      let holoM = 0;
      if (hasHoloStamp) {
        const dx = (u - 0.5) / 0.047;
        const dy = (vTop - 0.93) / 0.0185;
        holoM = 1 - smoothstep(0.76, 1.04, dx * dx + dy * dy);
      }

      const dstIdx = (dstY * w + x) * 4;
      maskBytes[dstIdx] = Math.round(artM * 255);
      maskBytes[dstIdx + 1] = Math.round(frameM * 255);
      maskBytes[dstIdx + 2] = Math.round(textProtectM * 255);
      maskBytes[dstIdx + 3] = Math.round(holoM * 255);

      normalBytes[dstIdx] = Math.round((nx * 0.5 + 0.5) * 255);
      normalBytes[dstIdx + 1] = Math.round((ny * 0.5 + 0.5) * 255);
      normalBytes[dstIdx + 2] = Math.round(mag * 255);
      normalBytes[dstIdx + 3] = Math.round(grain * 255);
    }
  }

  const cpu: BakedCpuMaps = { albedoCanvas, maskBytes, normalBytes, w, h };
  if (cacheKey) {
    if (bakedCpuCache.size >= MAX_BAKED_CPU_CACHE) {
      const oldestKey = bakedCpuCache.keys().next().value;
      if (oldestKey !== undefined) {
        const evicted = bakedCpuCache.get(oldestKey);
        bakedCpuCache.delete(oldestKey);
        if (evicted) {
          evicted.albedoCanvas.width = 0;
          evicted.albedoCanvas.height = 0;
        }
      }
    }
    bakedCpuCache.set(cacheKey, cpu);
  }

  const maskTex = new THREE.DataTexture(maskBytes, w, h, THREE.RGBAFormat);
  maskTex.minFilter = THREE.LinearFilter;
  maskTex.magFilter = THREE.LinearFilter;
  maskTex.needsUpdate = true;

  const normalTex = new THREE.DataTexture(normalBytes, w, h, THREE.RGBAFormat);
  normalTex.minFilter = THREE.LinearFilter;
  normalTex.magFilter = THREE.LinearFilter;
  normalTex.needsUpdate = true;

  return { cardTex, maskTex, normalTex };
}

const DEFAULT_ANCHORS = [
  new THREE.Vector2(0.16, 0.88),
  new THREE.Vector2(0.84, 0.82),
  new THREE.Vector2(0.28, 0.62),
  new THREE.Vector2(0.76, 0.56),
  new THREE.Vector2(0.88, 0.41),
  new THREE.Vector2(0.5, 0.08),
];

export type FoilCardHandle = {
  setUrl: (url: string) => void;
  setFinish: (
    finish: FoilFinishId,
    extra?: { neonColor?: NeonInkColor; patternKind?: PatternFoilKind },
  ) => void;
  setPointer: (x: number, y: number, hovering: boolean) => void;
  dispose: () => void;
};

const BORDER_TINT_VEC: Readonly<Record<CardBorderColor, [number, number, number]>> = {
  black: [0.85, 0.9, 1.0],
  white: [1.0, 0.98, 0.92],
  silver: [0.88, 0.93, 1.0],
  gold: [1.0, 0.84, 0.42],
  borderless: [0.92, 0.95, 1.0],
};

/**
 * Mounts the approved v3 WebGL2 18-treatment MTG foil shader into `host`.
 * Supports all 18 official finishes (11 core + 7 dedicated specialty foils),
 * border-color awareness, and square corners.
 */
export function mountFoilCardStage(
  host: HTMLElement,
  options: {
    url: string;
    finish: FoilFinishId;
    neonColor?: NeonInkColor;
    patternKind?: PatternFoilKind;
    borderColor?: CardBorderColor;
    squareCorners?: boolean;
    serialNumber?: string | null;
    canvasClassName?: string;
    onReady?: () => void;
  },
): FoilCardHandle | null {
  const sharedRenderer = sharedWebGLStudio.getRenderer();
  if (!sharedRenderer) return null;

  let disposed = false;
  let currentFinish: FoilFinishId = options.finish;
  let currentNeon: NeonInkColor = options.neonColor ?? "pink";
  let currentPattern: PatternFoilKind = options.patternKind ?? "mana_foil";
  const borderColor: CardBorderColor = options.borderColor ?? "black";
  let targetX = 0;
  let targetY = 0;
  let hovering = false;

  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  let curWidth = Math.max(180, host.clientWidth || 268);
  let curHeight = Math.max(
    180,
    host.clientHeight || Math.round((curWidth * 88) / 63),
  );
  const displayCanvas = document.createElement("canvas");
  displayCanvas.style.display = "block";
  displayCanvas.style.width = "100%";
  displayCanvas.style.height = "100%";
  if (options.canvasClassName) {
    displayCanvas.className = options.canvasClassName;
  }
  host.appendChild(displayCanvas);

  const scene = new THREE.Scene();
  const fovDeg = 28;
  const camera = new THREE.PerspectiveCamera(
    fovDeg,
    curWidth / curHeight,
    0.1,
    20,
  );
  // Analytic 1:1 framing with the 2D card frame underneath (`foilCanvasHost` has
  // `inset: -16%`, so the canvas is 1.32x the card box). Keeps 2D->3D handoff
  // pixel-exact with zero zoom pop while leaving full margin for +-16deg tilt.
  const canvasInsetScale = 1.32;
  const restCameraZ =
    (CARD_H * canvasInsetScale) / (2 * Math.tan((fovDeg * Math.PI) / 360));
  camera.position.set(0, 0, restCameraZ);

  const geometry = createCardGeometry(Boolean(options.squareCorners));
  const neonRgb = NEON_RGB[currentNeon];
  const borderRgb = BORDER_TINT_VEC[borderColor];
  let patternTex = getSharedPatternFoilTexture(currentPattern);
  const uniforms = {
    uCardTex: { value: null as THREE.Texture | null },
    uMaskTex: { value: null as THREE.Texture | null },
    uNormalTex: { value: null as THREE.Texture | null },
    uPatternTex: { value: patternTex as THREE.Texture | null },
    uFinish: { value: SHADER_INDEX[currentFinish] },
    uTime: { value: 0 },
    uTiltX: { value: 0 },
    uTiltY: { value: 0 },
    uEffectIntensity: { value: 0.9 },
    uStudioMode: { value: 0.35 },
    uLightSweep: { value: 0.15 },
    uLight1: { value: new THREE.Vector3(1.6, 2.2, 2.8) },
    uLight2: { value: new THREE.Vector3(-2.1, 1.4, 2.2) },
    uLight3: { value: new THREE.Vector3(0.4, -1.8, 2.4) },
    uHaloCenter: { value: new THREE.Vector2(0.5, 0.67) },
    uAnchors: { value: DEFAULT_ANCHORS },
    uHasGlints: { value: currentFinish === "nonfoil" ? 0.0 : 1.0 },
    uHover: { value: 0.0 },
    uNeonColor: { value: new THREE.Vector3(neonRgb[0], neonRgb[1], neonRgb[2]) },
    uNeonRainbow: {
      value:
        currentNeon === "rainbow" || currentNeon === "multicolor" ? 1.0 : 0.0,
    },
    uPatternKind: { value: PATTERN_INDEX[currentPattern] },
    uBorderTint: {
      value: new THREE.Vector3(borderRgb[0], borderRgb[1], borderRgb[2]),
    },
    uHasSerial: { value: options.serialNumber ? 1.0 : 0.0 },
  };

  const material = new THREE.ShaderMaterial({
    vertexShader: FOIL_VERTEX_SHADER,
    fragmentShader: FOIL_FRAGMENT_SHADER,
    uniforms,
    transparent: true,
  });
  const mesh = new THREE.Mesh(geometry, material);
  scene.add(mesh);

  let baked: BakedCardMaps | null = null;
  const reducedMotion = window.matchMedia(
    "(prefers-reduced-motion: reduce)",
  ).matches;
  const start = performance.now();
  let curX = 0;
  let curY = 0;
  let curHover = 0;
  let settling = false;
  let lastRenderMs = start;
  const IDLE_FOIL_FRAME_INTERVAL_MS = 30;

  const renderFrame = (now: number, _allowSchedule = true): void => {
    if (disposed) return;
    const dtSec = Math.min(Math.max((now - lastRenderMs) * 0.001, 0.001), 0.1);
    lastRenderMs = now;
    const t = (now - start) * 0.001;
    const isNonfoil = currentFinish === "nonfoil";
    uniforms.uFinish.value = SHADER_INDEX[currentFinish];
    uniforms.uHasGlints.value = isNonfoil ? 0.0 : 1.0;
    const activeNeon = NEON_RGB[currentNeon];
    uniforms.uNeonColor.value.set(activeNeon[0], activeNeon[1], activeNeon[2]);
    uniforms.uNeonRainbow.value =
      currentNeon === "rainbow" || currentNeon === "multicolor" ? 1.0 : 0.0;
    uniforms.uPatternKind.value = PATTERN_INDEX[currentPattern];

    const idleX = reducedMotion || isNonfoil ? 0 : Math.sin(t * 0.85) * 0.14;
    const idleY = reducedMotion || isNonfoil ? 0 : Math.cos(t * 0.65) * 0.22;
    const desiredX = hovering ? targetX : idleX;
    const desiredY = hovering ? targetY : idleY;
    const desiredHover = hovering ? 1 : 0;
    const damp = reducedMotion ? 0.5 : 1 - Math.exp(-7.5 * dtSec);
    const hoverDamp = reducedMotion ? 0.5 : 1 - Math.exp(-9 * dtSec);
    curX += (desiredX - curX) * damp;
    curY += (desiredY - curY) * damp;
    curHover += (desiredHover - curHover) * hoverDamp;
    if (
      isNonfoil &&
      Math.abs(desiredX - curX) < 0.0015 &&
      Math.abs(desiredY - curY) < 0.0015 &&
      Math.abs(desiredHover - curHover) < 0.0015
    ) {
      curX = desiredX;
      curY = desiredY;
      curHover = desiredHover;
      settling = false;
    }
    uniforms.uHover.value = curHover;

    mesh.rotation.x = curX * 0.22;
    mesh.rotation.y = curY * 0.28;
    uniforms.uTime.value = reducedMotion || isNonfoil ? 0.8 : t * 1.45;
    uniforms.uTiltX.value = curX;
    uniforms.uTiltY.value = curY;
    uniforms.uLightSweep.value =
      reducedMotion || isNonfoil
        ? curY * 1.2 + 0.2
        : curY * 1.2 + Math.sin(t * 0.7) * 0.35;

    const sweep = uniforms.uLightSweep.value;
    uniforms.uLight1.value.set(
      Math.sin(sweep * 1.1) * 2.2 + 0.8,
      2.1 + curX * 1.2,
      2.8,
    );
    sharedWebGLStudio.renderAndBlit(
      scene,
      camera,
      displayCanvas,
      curWidth,
      curHeight,
      dpr,
      1.0,
    );
  };

  let hasNotifiedReady = false;
  let compiled = false;
  let compilePromise: Promise<void>;
  if (typeof sharedRenderer.compileAsync === "function") {
    compilePromise = sharedRenderer
      .compileAsync(scene, camera)
      .then(
        () => {
          compiled = true;
        },
        () => {
          compiled = true;
        },
      );
  } else {
    compiled = true;
    compilePromise = Promise.resolve();
  }

  const unregisterLive = sharedWebGLStudio.registerLive({
    id: `foil-card:${Math.random().toString(36).slice(2)}`,
    isActive: () => {
      if (disposed || !compiled || !hasNotifiedReady || reducedMotion) return false;
      if (currentFinish === "nonfoil") return settling;
      return true;
    },
    render: (_renderer, now) => {
      if (
        currentFinish !== "nonfoil" &&
        !hovering &&
        curHover < 0.002 &&
        now - lastRenderMs < IDLE_FOIL_FRAME_INTERVAL_MS
      ) {
        return;
      }
      renderFrame(now, false);
    },
  });

  let resizeObserver: ResizeObserver | null = null;
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      if (disposed) return;
      const rect = entries[0]?.contentRect;
      if (!rect || rect.width < 16 || rect.height < 16) return;
      curWidth = Math.round(rect.width);
      curHeight = Math.round(rect.height);
      camera.aspect = curWidth / curHeight;
      camera.updateProjectionMatrix();
      if (baked && compiled) renderFrame(performance.now(), false);
      if (!reducedMotion) sharedWebGLStudio.wake();
    });
    resizeObserver.observe(host);
  }

  let loadGen = 0;
  let activeImg: HTMLImageElement | null = null;
  let loadedUrl = "";

  let pendingApplyAfterCompile = false;
  const applyBakedMaps = (nextBaked: BakedCardMaps): void => {
    const prevBaked = baked;
    baked = nextBaked;
    uniforms.uCardTex.value = baked.cardTex;
    uniforms.uMaskTex.value = baked.maskTex;
    uniforms.uNormalTex.value = baked.normalTex;
    prevBaked?.cardTex.dispose();
    prevBaked?.maskTex.dispose();
    prevBaked?.normalTex.dispose();
    const finishApply = (): void => {
      pendingApplyAfterCompile = false;
      if (disposed) return;
      renderFrame(performance.now(), false);
      if (!hasNotifiedReady) {
        hasNotifiedReady = true;
        options.onReady?.();
        if (!reducedMotion) {
          sharedWebGLStudio.wake();
        }
      }
    };
    if (compiled) {
      finishApply();
    } else if (!pendingApplyAfterCompile) {
      pendingApplyAfterCompile = true;
      void compilePromise.then(finishApply);
    }
  };

  const loadTextureUrl = (nextUrl: string): void => {
    if (disposed || !nextUrl || nextUrl === loadedUrl) return;
    loadedUrl = nextUrl;
    const gen = ++loadGen;
    if (activeImg) {
      activeImg.onload = null;
      activeImg.onerror = null;
    }
    const cacheKey = `${nextUrl}|${borderColor}|${options.serialNumber ?? ""}`;
    const cached = bakedCpuCache.get(cacheKey);
    if (cached) {
      bakedCpuCache.delete(cacheKey);
      bakedCpuCache.set(cacheKey, cached);
      applyBakedMaps(
        buildTexturesFromCpuMaps(
          cached,
          sharedRenderer.capabilities.getMaxAnisotropy(),
        ),
      );
      return;
    }
    const img = new Image();
    activeImg = img;
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => {
      if (disposed || gen !== loadGen) return;
      try {
        const nextBaked = buildCardTextures(
          img,
          sharedRenderer.capabilities.getMaxAnisotropy(),
          borderColor,
          options.serialNumber,
          cacheKey,
        );
        applyBakedMaps(nextBaked);
      } catch {
        // Cross-origin canvas read blocked; caller keeps CSS fallback visible.
      }
    };
    img.src = nextUrl;
  };
  loadTextureUrl(options.url);

  return {
    setUrl: (nextUrl: string) => {
      loadTextureUrl(nextUrl);
    },
    setFinish: (
      next: FoilFinishId,
      extra?: { neonColor?: NeonInkColor; patternKind?: PatternFoilKind },
    ) => {
      currentFinish = next;
      if (extra?.neonColor) currentNeon = extra.neonColor;
      if (extra?.patternKind && extra.patternKind !== currentPattern) {
        currentPattern = extra.patternKind;
        patternTex = getSharedPatternFoilTexture(currentPattern);
        uniforms.uPatternTex.value = patternTex;
      }
      settling = true;
      if (baked && compiled && !disposed) {
        renderFrame(performance.now(), false);
      }
      if (!reducedMotion) {
        sharedWebGLStudio.wake();
      }
    },
    setPointer: (x: number, y: number, isHovering: boolean) => {
      targetX = x;
      targetY = y;
      hovering = isHovering;
      settling = true;
      if (reducedMotion && baked && compiled && !disposed) {
        renderFrame(performance.now(), false);
      } else {
        sharedWebGLStudio.wake();
      }
    },
    dispose: () => {
      disposed = true;
      unregisterLive();
      resizeObserver?.disconnect();
      resizeObserver = null;
      loadGen += 1;
      if (activeImg) {
        activeImg.onload = null;
        activeImg.onerror = null;
        activeImg.src = "";
        activeImg = null;
      }
      baked?.cardTex.dispose();
      baked?.maskTex.dispose();
      baked?.normalTex.dispose();
      geometry.dispose();
      material.dispose();
      displayCanvas.remove();
    },
  };
}


export type FoilCardStillOptions = {
  url: string;
  finish: FoilFinishId;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  borderColor?: CardBorderColor;
  squareCorners?: boolean;
  serialNumber?: string | null;
};

type SharedStillRenderer = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  roundMesh: THREE.Mesh;
  squareMesh: THREE.Mesh;
  uniforms: {
    uCardTex: { value: THREE.Texture | null };
    uMaskTex: { value: THREE.Texture | null };
    uNormalTex: { value: THREE.Texture | null };
    uPatternTex: { value: THREE.Texture | null };
    uFinish: { value: number };
    uTime: { value: number };
    uTiltX: { value: number };
    uTiltY: { value: number };
    uEffectIntensity: { value: number };
    uStudioMode: { value: number };
    uLightSweep: { value: number };
    uLight1: { value: THREE.Vector3 };
    uLight2: { value: THREE.Vector3 };
    uLight3: { value: THREE.Vector3 };
    uHaloCenter: { value: THREE.Vector2 };
    uAnchors: { value: THREE.Vector2[] };
    uHasGlints: { value: number };
    uHover: { value: number };
    uNeonColor: { value: THREE.Vector3 };
    uNeonRainbow: { value: number };
    uPatternKind: { value: number };
    uBorderTint: { value: THREE.Vector3 };
    uHasSerial: { value: number };
  };
  patternCache: Map<PatternFoilKind, THREE.Texture>;
  compilePromise: Promise<void>;
  compiled: boolean;
};

const STILL_W = 315;
const STILL_H = 440;
const STILL_CACHE_MAX = 200;

let sharedStill: SharedStillRenderer | null = null;
let sharedStillFailed = false;
const stillCache = new Map<string, string>();
const stillInFlight = new Map<string, Promise<string | null>>();

sharedWebGLStudio.onContextRestored(() => {
  sharedStill = null;
  sharedStillFailed = false;
});

function getSharedStillRenderer(): SharedStillRenderer | null {
  if (sharedStill) return sharedStill;
  if (sharedStillFailed) return null;
  try {
    const renderer = sharedWebGLStudio.getRenderer();
    if (!renderer) {
      // Renderer may be transiently unavailable during context loss; do not permanently latch failure.
      return null;
    }

    const scene = new THREE.Scene();
    const fovDeg = 28;
    const camera = new THREE.PerspectiveCamera(
      fovDeg,
      STILL_W / STILL_H,
      0.1,
      20,
    );
    const cameraZ = CARD_H / (2 * Math.tan((fovDeg * Math.PI) / 360));
    camera.position.set(0, 0, cameraZ);

    const defaultPattern = getSharedPatternFoilTexture("mana_foil");

    const defaultNeon = NEON_RGB.pink;
    const defaultBorder = BORDER_TINT_VEC.black;
    const uniforms: SharedStillRenderer["uniforms"] = {
      uCardTex: { value: null },
      uMaskTex: { value: null },
      uNormalTex: { value: null },
      uPatternTex: { value: defaultPattern },
      uFinish: { value: 0 },
      uTime: { value: 1.4 },
      uTiltX: { value: 0.2 },
      uTiltY: { value: 0.24 },
      uEffectIntensity: { value: 0.95 },
      uStudioMode: { value: 0.42 },
      uLightSweep: { value: 0.36 },
      uLight1: { value: new THREE.Vector3(1.5, 2.2, 2.8) },
      uLight2: { value: new THREE.Vector3(-2.1, 1.4, 2.2) },
      uLight3: { value: new THREE.Vector3(0.4, -1.8, 2.4) },
      uHaloCenter: { value: new THREE.Vector2(0.5, 0.67) },
      uAnchors: { value: DEFAULT_ANCHORS },
      uHasGlints: { value: 1.0 },
      uHover: { value: 0.45 },
      uNeonColor: {
        value: new THREE.Vector3(defaultNeon[0], defaultNeon[1], defaultNeon[2]),
      },
      uNeonRainbow: { value: 0.0 },
      uPatternKind: { value: PATTERN_INDEX.mana_foil },
      uBorderTint: {
        value: new THREE.Vector3(
          defaultBorder[0],
          defaultBorder[1],
          defaultBorder[2],
        ),
      },
      uHasSerial: { value: 0.0 },
    };

    const material = new THREE.ShaderMaterial({
      vertexShader: FOIL_VERTEX_SHADER,
      fragmentShader: FOIL_FRAGMENT_SHADER,
      uniforms,
      transparent: true,
    });
    const roundMesh = new THREE.Mesh(createCardGeometry(false), material);
    const squareMesh = new THREE.Mesh(createCardGeometry(true), material);
    squareMesh.visible = false;
    scene.add(roundMesh);
    scene.add(squareMesh);

    const state: SharedStillRenderer = {
      renderer,
      scene,
      camera,
      roundMesh,
      squareMesh,
      uniforms,
      patternCache: sharedPatternTextures,
      compilePromise: Promise.resolve(),
      compiled: typeof renderer.compileAsync !== "function",
    };
    if (!state.compiled) {
      state.compilePromise = renderer.compileAsync(scene, camera).then(
        () => {
          state.compiled = true;
        },
        () => {
          state.compiled = true;
        },
      );
    }

    sharedStill = state;
    return sharedStill;
  } catch {
    sharedStillFailed = true;
    return null;
  }
}

function loadImageCors(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

function stillCacheKey(options: FoilCardStillOptions): string {
  return [
    options.url,
    options.finish,
    options.neonColor ?? "",
    options.patternKind ?? "",
    options.borderColor ?? "black",
    options.squareCorners ? "1" : "0",
    options.serialNumber ?? "",
  ].join("|");
}

/**
 * Renders a static grid-tile preview using the exact same WebGL2 18-treatment
 * GLSL foil shader as `mountFoilCardStage`, sharing a single offscreen WebGL2
 * context across the entire app and caching the result by card + treatment.
 */
export function renderFoilCardStill(
  options: FoilCardStillOptions,
): Promise<string | null> {
  const key = stillCacheKey(options);
  const cached = stillCache.get(key);
  if (cached) return Promise.resolve(cached);

  const pending = stillInFlight.get(key);
  if (pending) return pending;

  const task = (async (): Promise<string | null> => {
    // Kick off off-thread shader compilation in parallel with card image download.
    const prewarmCtx = getSharedStillRenderer();
    const [img] = await Promise.all([
      loadImageCors(options.url),
      prewarmCtx?.compilePromise ?? Promise.resolve(),
    ]);
    if (!img) return null;

    const neon = options.neonColor ?? "pink";
    const pattern = options.patternKind ?? "mana_foil";
    const border = options.borderColor ?? "black";
    const cpuCacheKey = `${options.url}|${border}|${options.serialNumber ?? ""}`;

    return new Promise<string | null>((resolve) => {
      const enqueueDraw = (): void => {
        sharedWebGLStudio.enqueueStill(() => {
          const ctx = getSharedStillRenderer();
          if (!ctx) {
            resolve(null);
            return;
          }
          if (!ctx.compiled) {
            void ctx.compilePromise.then(enqueueDraw);
            return;
          }
        const patternTex = getSharedPatternFoilTexture(pattern);

        let baked: BakedCardMaps | null = null;
        try {
          baked = buildCardTextures(
            img,
            ctx.renderer.capabilities.getMaxAnisotropy(),
            border,
            options.serialNumber,
            cpuCacheKey,
          );
          const neonRgb = NEON_RGB[neon];
          const borderRgb = BORDER_TINT_VEC[border];
          ctx.uniforms.uCardTex.value = baked.cardTex;
          ctx.uniforms.uMaskTex.value = baked.maskTex;
          ctx.uniforms.uNormalTex.value = baked.normalTex;
          ctx.uniforms.uPatternTex.value = patternTex;
          ctx.uniforms.uFinish.value = SHADER_INDEX[options.finish];
          ctx.uniforms.uHasGlints.value =
            options.finish === "nonfoil" ? 0.0 : 1.0;
          ctx.uniforms.uNeonColor.value.set(neonRgb[0], neonRgb[1], neonRgb[2]);
          ctx.uniforms.uNeonRainbow.value =
            neon === "rainbow" || neon === "multicolor" ? 1.0 : 0.0;
          ctx.uniforms.uPatternKind.value = PATTERN_INDEX[pattern];
          ctx.uniforms.uBorderTint.value.set(
            borderRgb[0],
            borderRgb[1],
            borderRgb[2],
          );
          ctx.uniforms.uHasSerial.value = options.serialNumber ? 1.0 : 0.0;

          ctx.roundMesh.visible = !options.squareCorners;
          ctx.squareMesh.visible = Boolean(options.squareCorners);
          const vp = sharedWebGLStudio.prepareViewport(STILL_W, STILL_H);
          if (!vp) {
            resolve(null);
            return;
          }
          vp.renderer.toneMappingExposure = 1.0;
          vp.renderer.render(ctx.scene, ctx.camera);

          const dataUrl = sharedWebGLStudio.captureRegionDataUrl(
            vp.pixelW,
            vp.pixelH,
            vp.srcY,
            "image/png",
          );
          if (!dataUrl) {
            resolve(null);
            return;
          }
          if (stillCache.size >= STILL_CACHE_MAX) {
            const oldestKey = stillCache.keys().next().value;
            if (oldestKey !== undefined) stillCache.delete(oldestKey);
          }
          stillCache.set(key, dataUrl);
          resolve(dataUrl);
        } catch {
          resolve(null);
        } finally {
          baked?.cardTex.dispose();
          baked?.maskTex.dispose();
          baked?.normalTex.dispose();
          ctx.uniforms.uCardTex.value = null;
          ctx.uniforms.uMaskTex.value = null;
          ctx.uniforms.uNormalTex.value = null;
        }
        });
      };
      enqueueDraw();
    });
  })().finally(() => {
    stillInFlight.delete(key);
  });

  stillInFlight.set(key, task);
  return task;
}
