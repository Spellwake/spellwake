import * as THREE from "three";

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
  | "double_rainbow";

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

  vec3 spectrum(float t) {
    float x = fract(t);
    vec3 c0 = vec3(0.05, 0.80, 0.46);
    vec3 c1 = vec3(0.06, 0.78, 0.96);
    vec3 c2 = vec3(0.18, 0.36, 0.96);
    vec3 c3 = vec3(0.58, 0.16, 0.92);
    vec3 c4 = vec3(0.92, 0.20, 0.52);
    vec3 c5 = vec3(0.98, 0.72, 0.16);
    vec3 raw;
    if (x < 0.17)      raw = mix(c0, c1, smoothstep(0.00, 0.17, x));
    else if (x < 0.34) raw = mix(c1, c2, smoothstep(0.17, 0.34, x));
    else if (x < 0.52) raw = mix(c2, c3, smoothstep(0.34, 0.52, x));
    else if (x < 0.68) raw = mix(c3, c4, smoothstep(0.52, 0.68, x));
    else if (x < 0.84) raw = mix(c4, c5, smoothstep(0.68, 0.84, x));
    else               raw = mix(c5, c0, smoothstep(0.84, 1.00, x));
    float lum = dot(raw, vec3(0.2126, 0.7152, 0.0722));
    return mix(vec3(lum), raw, mix(0.88, 1.04, uStudioMode));
  }

  vec3 oilSlickSpectrum(float t) {
    float x = fract(t);
    vec3 c0 = vec3(0.03, 0.72, 0.44);
    vec3 c1 = vec3(0.04, 0.48, 0.92);
    vec3 c2 = vec3(0.42, 0.12, 0.88);
    vec3 c3 = vec3(0.82, 0.14, 0.44);
    vec3 c4 = vec3(0.96, 0.64, 0.12);
    vec3 raw;
    if (x < 0.22)      raw = mix(c0, c1, smoothstep(0.0, 0.22, x));
    else if (x < 0.46) raw = mix(c1, c2, smoothstep(0.22, 0.46, x));
    else if (x < 0.68) raw = mix(c2, c3, smoothstep(0.46, 0.68, x));
    else if (x < 0.85) raw = mix(c3, c4, smoothstep(0.68, 0.85, x));
    else               raw = mix(c4, c0, smoothstep(0.85, 1.0, x));
    float lum = dot(raw, vec3(0.2126, 0.7152, 0.0722));
    return mix(vec3(lum), raw, mix(0.86, 1.04, uStudioMode));
  }

  vec2 crossedGrating(vec2 aspUv, float phaseShift, float freq) {
    float dA = aspUv.x * 0.788 + aspUv.y * 0.616;
    float dB = aspUv.x * 0.788 - aspUv.y * 0.616;
    float gA = 0.5 + 0.5 * sin(dA * freq + phaseShift * 8.5);
    float gB = 0.5 + 0.5 * sin(dB * (freq * 0.91) - phaseShift * 7.2);
    float sparkle = pow(gA * 0.58 + gB * 0.42, 1.8);
    float microPerturb = (gA - 0.5) * 0.5 + (gB - 0.5) * 0.5;
    return vec2(sparkle, microPerturb);
  }

  float metallicRimBevel(vec2 uv, vec3 N, vec3 V, float tiltAngle) {
    vec2 e = min(uv, 1.0 - uv);
    float dEdge = min(e.x, e.y * 1.396);
    float outerLip = smoothstep(0.0005, 0.0045, dEdge) * (1.0 - smoothstep(0.0045, 0.0125, dEdge));
    float innerLip = smoothstep(0.036, 0.041, dEdge) * (1.0 - smoothstep(0.041, 0.047, dEdge)) * 0.42;
    vec2 edgeDir = normalize(uv - 0.5 + vec2(1e-5));
    float sweepLobe = 0.35 + 0.65 * pow(0.5 + 0.5 * cos(atan(edgeDir.y, edgeDir.x) - tiltAngle * 2.2 - 0.85), 2.4);
    float ndv = clamp(dot(N, V), 0.0, 1.0);
    float graze = 0.40 + 0.60 * pow(1.0 - ndv, 1.6);
    return (outerLip * 1.15 + innerLip) * sweepLobe * graze;
  }

  float ggxSpec(vec3 N, vec3 V, vec3 L, float rough) {
    vec3 H = normalize(V + L);
    float ndh = max(dot(N, H), 0.0);
    float ndv = max(dot(N, V), 0.001);
    float ndl = max(dot(N, L), 0.001);
    float a = rough * rough;
    float a2 = a * a;
    float denom = ndh * ndh * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * denom * denom + 1e-5);
    float k = (rough + 1.0);
    k = (k * k) * 0.125;
    float gv = ndv / (ndv * (1.0 - k) + k);
    float gl = ndl / (ndl * (1.0 - k) + k);
    return D * gv * gl / (4.0 * ndv * ndl + 1e-4);
  }

  vec4 voronoiFacet(vec2 x) {
    vec2 n = floor(x);
    vec2 f = fract(x);
    vec2 mg, mr;
    vec2 bestId = vec2(0.0);
    float md = 8.0;
    for (int j = -1; j <= 1; j++) {
      for (int i = -1; i <= 1; i++) {
        vec2 g = vec2(float(i), float(j));
        vec2 o = hash22(n + g);
        vec2 r = g + o - f;
        float d = dot(r, r);
        if (d < md) {
          md = d;
          mr = r;
          mg = g;
          bestId = n + g;
        }
      }
    }
    float edgeDist = 8.0;
    for (int j = -1; j <= 1; j++) {
      for (int i = -1; i <= 1; i++) {
        vec2 g = mg + vec2(float(i), float(j));
        vec2 o = hash22(n + g);
        vec2 r = g + o - f;
        if (dot(mr - r, mr - r) > 0.00001) {
          edgeDist = min(edgeDist, dot(0.5 * (mr + r), normalize(r - mr)));
        }
      }
    }
    return vec4(bestId, edgeDist, sqrt(md));
  }

  vec3 starGlintChromatic(vec2 uv, vec2 center, float size, float intensity, vec3 tint) {
    vec2 d = (uv - center) * vec2(1.0, 1.396);
    float r = length(d);
    if (r > size * 2.4) return vec3(0.0);
    float core = exp(-r * r / (size * size * 0.015));
    float halo = exp(-r * r / (size * size * 0.085)) * 0.34;
    float hSpike = exp(-abs(d.y) / (size * 0.024)) * exp(-abs(d.x) / (size * 0.96));
    float vSpike = exp(-abs(d.x) / (size * 0.024)) * exp(-abs(d.y) / (size * 0.96));
    vec2 dr = vec2(d.x + d.y, d.x - d.y) * 0.7071;
    float diagSpike = (
      exp(-abs(dr.y) / (size * 0.030)) * exp(-abs(dr.x) / (size * 0.40)) +
      exp(-abs(dr.x) / (size * 0.030)) * exp(-abs(dr.y) / (size * 0.40))
    ) * 0.42;
    float armMask = (hSpike + vSpike) * 1.08 + diagSpike;
    vec3 coreCol = mix(vec3(1.0, 0.99, 0.97), tint, 0.16) * (core * 1.65 + halo);
    vec3 armCol = mix(vec3(1.0), tint, 0.44) * armMask;
    return (coreCol + armCol) * intensity;
  }

  void main() {
    vec2 uv = vUv;
    vec2 aspUv = vec2(uv.x, uv.y * 1.396);

    // Decode sRGB card scan to linear deterministically so ACES + colorspace_fragment
    // never double-gamma wash out card art or black rules ink.
    vec3 srgbAlbedo = texture2D(uCardTex, uv).rgb;
    vec3 albedo = pow(max(srgbAlbedo, vec3(0.0)), vec3(2.2));
    vec4 mask = texture2D(uMaskTex, uv);
    vec4 normData = texture2D(uNormalTex, uv);

    float artMask = mask.r;
    float frameMask = mask.g;
    float textProtect = mask.b;
    float holoStamp = mask.a;

    vec2 edgeBox = min(uv, 1.0 - uv);
    float innerCard = smoothstep(0.036, 0.048, edgeBox.x) * smoothstep(0.028, 0.040, edgeBox.y);
    float bottomCollector = smoothstep(0.056, 0.072, uv.y);
    float innerPlayfield = innerCard * bottomCollector;
    float outerBorder = 1.0 - innerPlayfield;

    float luma = dot(albedo, vec3(0.2126, 0.7152, 0.0722));
    float darkInk = smoothstep(0.28, 0.05, luma);
    float inkProtect = textProtect * darkInk;

    float foilRegion = clamp(artMask * 1.04 + frameMask * 1.06, 0.0, 1.0) * innerCard;
    foilRegion *= (1.0 - textProtect * 0.90);
    foilRegion *= (1.0 - inkProtect * 0.98);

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
    float fresnel = pow(1.0 - ndv, 2.8);

    float halfX = dot(H1, T);
    float halfY = dot(H1, B);
    float tiltAngle = (halfX * 1.95 + halfY * 1.35) + (uTiltY * 0.72 + uTiltX * 0.48);

    float diff1 = max(dot(N0, L1), 0.0);
    float diff2 = max(dot(N0, L2), 0.0);
    float baseLitNat = 0.65 + 0.28 * diff1 + 0.11 * diff2;
    float baseLitSho = 0.55 + 0.40 * diff1 + 0.15 * diff2;
    float baseLit = mix(baseLitNat, baseLitSho, uStudioMode);

    vec3 lightWarmth = mix(vec3(1.01, 0.99, 0.96), vec3(1.00, 1.00, 1.02), uStudioMode);
    vec3 crispAlbedo = albedo * mix(1.0, 0.65, inkProtect);
    vec3 col = crispAlbedo * baseLit * lightWarmth;

    float modeGain = mix(0.94, 1.26, uStudioMode);
    float fx = uEffectIntensity * modeGain;

    float rimBevel = metallicRimBevel(uv, N0, V, tiltAngle);
    vec2 fineGrate = crossedGrating(aspUv, tiltAngle, 255.0);

    if (uFinish == 0) {
      float fineFiber = (vnoise(aspUv * 195.0) - 0.5) * 0.038 + paperGrain * 0.022;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.045 + fineFiber) + B * (sobelXY.y * 0.045 - fineFiber * 0.7));
      float rough = mix(0.66, 0.82, outerBorder);
      rough = mix(rough, 0.74, textProtect);
      float inkAtten = 1.0 - inkProtect * 0.78;
      float s1 = ggxSpec(N, V, L1, rough) * 0.045 * inkAtten * mix(0.85, 1.25, uStudioMode);
      float s2 = ggxSpec(N, V, L2, rough + 0.08) * 0.024 * inkAtten;
      col += vec3(1.0, 0.97, 0.93) * s1 + vec3(0.86, 0.91, 1.0) * s2;
      if (holoStamp > 0.05) {
        float stPhase = uv.x * 16.0 + tiltAngle * 2.1;
        vec3 stSpec = spectrum(stPhase) * (0.50 + 0.68 * ggxSpec(N0, V, L1, 0.16));
        col = mix(col, col * 0.36 + stSpec * 0.72, holoStamp * 0.88);
      }
    }
    else if (uFinish == 1) {
      float gPerturb = fineGrate.y * 0.06;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.30 + gPerturb) + B * (sobelXY.y * 0.30 - gPerturb * 0.8));
      float diag1 = uv.x * 0.86 + uv.y * 0.58;
      float diag2 = uv.x * 0.54 - uv.y * 0.82;
      float sweep1 = diag1 * 1.85 + tiltAngle * 1.08 + ndv * 0.55;
      float sweep2 = diag2 * 1.40 - tiltAngle * 0.72 + 0.30;
      vec3 rain1 = spectrum(sweep1);
      vec3 rain2 = spectrum(sweep2);
      float band1 = exp(-pow(sin((diag1 * 2.05 + tiltAngle * 1.15 - 0.18) * PI), 2.0) * 4.2);
      float band2 = exp(-pow(sin((diag2 * 1.38 - tiltAngle * 0.82 + 0.42) * PI), 2.0) * 5.0);
      float spec1 = ggxSpec(N, V, L1, 0.18);
      float spec2 = ggxSpec(N, V, L2, 0.24);
      float spec3 = ggxSpec(N, V, L3, 0.26);
      float shadowRichness = mix(1.08, 0.56, smoothstep(0.06, 0.82, luma));
      float foilMask = foilRegion * mix(shadowRichness, 0.92, frameMask * 0.76);
      col *= mix(1.0, 0.78, clamp(foilMask * 0.62, 0.0, 0.68));
      float grateMod = 0.68 + 0.60 * fineGrate.x;
      vec3 foilColor = (rain1 * (0.05 + 0.72 * band1) + rain2 * (0.025 + 0.36 * band2)) * grateMod;
      vec3 tintedFoil = foilColor * mix(vec3(1.0), albedo * 1.12 + 0.14, artMask * 0.58);
      col += tintedFoil * foilMask * (0.34 + 0.34 * fresnel) * fx;
      col += mix(rain1, vec3(1.0, 0.98, 0.94), 0.22) * foilMask * (spec1 * 0.18 + spec2 * 0.11 + spec3 * 0.07) * fx;
      col += mix(vec3(1.0, 0.98, 0.95), rain1, 0.50) * edgeMag * foilMask * (0.16 + 0.34 * band1) * fx;
      col += mix(vec3(0.95, 0.97, 1.0), rain1, 0.44) * rimBevel * (0.42 + 0.38 * band1) * fx;
      col += rain1 * textProtect * (1.0 - darkInk) * 0.012 * (0.20 + band1) * fx;
      col += vec3(0.86, 0.90, 0.98) * outerBorder * ggxSpec(N0, V, L1, 0.38) * 0.07;
    }
    else if (uFinish == 2) {
      vec2 g1 = aspUv * 185.0;
      vec2 id1 = floor(g1);
      vec2 f1 = fract(g1) - 0.5;
      vec3 r1 = hash32(id1);
      vec2 g2 = aspUv * 370.0 + vec2(37.2, 19.8);
      vec2 id2 = floor(g2);
      vec3 r2 = hash32(id2);
      vec3 nFlake1 = normalize(N0 + T * ((r1.x - 0.5) * 1.45 + sobelXY.x * 0.24) + B * ((r1.y - 0.5) * 1.45 + sobelXY.y * 0.24));
      vec3 nFlake2 = normalize(N0 + T * ((r2.x - 0.5) * 1.55) + B * ((r2.y - 0.5) * 1.55));
      float spk1 = (pow(max(dot(nFlake1, H1), 0.0), 110.0) * 1.85 + pow(max(dot(nFlake1, H2), 0.0), 95.0) * 1.15) * smoothstep(0.46, 0.95, r1.z);
      float spk2 = (pow(max(dot(nFlake2, H1), 0.0), 140.0) * 2.25 + pow(max(dot(nFlake2, H3), 0.0), 120.0) * 1.45) * smoothstep(0.54, 0.96, r2.z);
      float grainShape = smoothstep(0.48, 0.10, length(f1));
      float microTex = (r1.z * 0.62 + r2.z * 0.38) - 0.5;
      float darkShadow = smoothstep(0.42, 0.02, luma) * artMask;
      float frameEtch = clamp(frameMask * 1.18 + edgeMag * 0.42 * innerPlayfield, 0.0, 1.0) * innerPlayfield;
      float sparkleZone = clamp(frameEtch * 1.22 + darkShadow * 0.85 + artMask * 0.14, 0.0, 1.0) * innerPlayfield;
      sparkleZone *= (1.0 - textProtect * 0.94) * (1.0 - darkInk * textProtect);
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.36 + microTex * 0.11) + B * (sobelXY.y * 0.36 - microTex * 0.11));
      float sweepDiag = uv.x * 1.20 + uv.y * 0.68 + tiltAngle * 1.02;
      float metalBand = exp(-pow(sin(sweepDiag * PI), 2.0) * 2.6);
      float metalAngle = 0.38 + 0.62 * metalBand;
      vec3 bronzeFrame = mix(vec3(0.14, 0.09, 0.05), vec3(0.68, 0.45, 0.20), clamp(luma * 0.72 + 0.18, 0.0, 1.0)) * (0.58 + 0.74 * metalAngle);
      vec3 pewterArt = col * mix(vec3(0.60, 0.58, 0.62), vec3(1.04, 0.96, 0.86), smoothstep(0.06, 0.76, luma));
      col = mix(col, pewterArt, artMask * 0.62);
      col = mix(col, bronzeFrame, clamp(frameMask * 0.90, 0.0, 0.90) * innerPlayfield * (1.0 - textProtect * 0.94));
      vec3 warmBronze = vec3(0.96, 0.68, 0.32);
      vec3 champGold  = vec3(1.00, 0.90, 0.68);
      vec3 gunmetal   = vec3(0.58, 0.68, 0.80);
      float broadSpec1 = ggxSpec(N, V, L1, 0.28);
      float broadSpec2 = ggxSpec(N, V, L2, 0.34);
      col += mix(warmBronze, gunmetal, 0.26) * (broadSpec1 * 0.30 + broadSpec2 * 0.18) * (frameEtch + darkShadow * 0.65) * (1.0 - textProtect * 0.92) * fx;
      col += warmBronze * (0.06 + 0.16 * metalBand) * (0.5 + microTex) * frameEtch * (1.0 - textProtect * 0.92) * fx;
      col += champGold * edgeMag * (frameEtch * 0.42 + darkShadow * 0.28 + artMask * 0.14) * (0.42 + 0.70 * metalAngle) * fx;
      float flakeEnv = 0.52 + 0.68 * metalBand;
      col += mix(warmBronze, champGold, r1.x) * spk1 * grainShape * sparkleZone * 0.82 * flakeEnv * fx;
      col += mix(champGold, vec3(1.0, 0.94, 0.78), r2.y) * spk2 * sparkleZone * 0.88 * flakeEnv * fx;
      col += mix(warmBronze, champGold, 0.55) * rimBevel * (0.55 + 0.45 * metalBand) * fx;
      col += vec3(0.90, 0.80, 0.64) * textProtect * (1.0 - darkInk) * 0.018;
      col += vec3(0.76, 0.66, 0.52) * outerBorder * ggxSpec(N0, V, L1, 0.44) * 0.07;
    }
    else if (uFinish == 3) {
      float gPerturb = fineGrate.y * 0.04;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.24 + gPerturb) + B * (sobelXY.y * 0.24 - gPerturb));
      float waveCoord = uv.x * 0.86 + uv.y * 0.54 + tiltAngle * 0.82;
      float wave1 = exp(-pow(sin(waveCoord * 1.95), 2.0) * 2.8);
      float wave2 = exp(-pow(sin((uv.x * 0.48 - uv.y * 0.80 - tiltAngle * 0.56) * 1.65), 2.0) * 3.8);
      float lightWave = clamp(wave1 * 1.05 + wave2 * 0.46, 0.0, 1.25);
      float galaxyZone = clamp(artMask * 1.06 + frameMask * 1.02, 0.0, 1.0) * innerPlayfield;
      galaxyZone *= (1.0 - textProtect * 0.92) * (1.0 - inkProtect * 0.98);
      col *= mix(1.0, 0.58, galaxyZone * clamp(fx * 0.64, 0.0, 0.80));
      vec3 nebulaA = mix(vec3(0.03, 0.40, 0.88), vec3(0.52, 0.10, 0.90), 0.5 + 0.5 * sin(waveCoord * 3.2));
      vec3 nebulaB = mix(vec3(0.03, 0.72, 0.58), vec3(0.84, 0.18, 0.58), 0.5 + 0.5 * cos(waveCoord * 2.6 - 1.1));
      vec3 nebulaWash = mix(nebulaA, nebulaB, 0.46) * (0.68 + 0.64 * fineGrate.x);
      col += nebulaWash * galaxyZone * (0.04 + 0.24 * lightWave) * mix(1.0, 0.45, smoothstep(0.35, 0.85, luma)) * fx;
      vec3 orbAccum = vec3(0.0);
      vec2 orbGrid = aspUv * 5.0;
      vec2 oId = floor(orbGrid);
      vec2 oF = fract(orbGrid) - 0.5;
      for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
          vec2 nb = oId + vec2(float(i), float(j));
          vec3 h = hash32(nb + 11.3);
          if (h.z > 0.34) {
            vec2 center = vec2(float(i), float(j)) + (h.xy - 0.5) * 0.58;
            vec2 d = oF - center;
            float dist = length(d);
            float rad = 0.16 + fract(h.x * 13.7) * 0.22;
            float disc = smoothstep(rad, rad * 0.18, dist);
            float rim = smoothstep(rad * 0.14, 0.0, abs(dist - rad * 0.86)) * 0.92;
            float ring = 0.0;
            if (h.z > 0.62) {
              float ang = (h.x - 0.5) * 2.6;
              mat2 rm = mat2(cos(ang), -sin(ang), sin(ang), cos(ang));
              vec2 rd = rm * d;
              rd.y *= 3.0;
              float rDist = length(rd);
              ring = smoothstep(0.032, 0.0, abs(rDist - rad * 1.52)) * 1.10;
            }
            float orbT = fract(h.z * 4.7 + tiltAngle * 0.48 + uv.x * 0.55);
            vec3 cosmicHue = mix(
              spectrum(orbT),
              mix(vec3(0.08, 0.88, 0.98), vec3(0.98, 0.72, 0.22), fract(h.y * 6.3)),
              0.34
            );
            float orbWake = smoothstep(0.18, 0.92, lightWave * (0.82 + 0.48 * h.x));
            orbAccum += cosmicHue * (disc * 0.42 + rim * 0.88 + ring * 0.96) * orbWake;
          }
        }
      }
      vec2 midGrid = aspUv * 12.2 + vec2(4.2, 7.1);
      vec2 mId = floor(midGrid);
      vec2 mF = fract(midGrid) - 0.5;
      vec3 hM = hash32(mId + 41.7);
      if (hM.z > 0.34) {
        vec2 md = mF - (hM.xy - 0.5) * 0.48;
        float mRad = 0.15 + fract(hM.y * 9.3) * 0.17;
        float mDisc = smoothstep(mRad, mRad * 0.20, length(md));
        float mRim = smoothstep(0.034, 0.0, abs(length(md) - mRad * 0.85)) * 0.76;
        float mAct = smoothstep(0.20, 0.92, lightWave * (0.84 + 0.46 * hM.x));
        vec3 mHue = spectrum(hM.z * 1.8 + tiltAngle * 0.54 + 0.12);
        orbAccum += mHue * (mDisc * 0.62 + mRim * 0.88) * mAct * 0.86;
      }
      vec2 starGrid = aspUv * 32.0 + vec2(17.5, 3.8);
      vec2 sId = floor(starGrid);
      vec2 sF = fract(starGrid) - 0.5;
      vec3 hS = hash32(sId + 89.2);
      if (hS.z > 0.52) {
        vec2 sd = sF - (hS.xy - 0.5) * 0.56;
        float star = pow(smoothstep(0.16, 0.0, length(sd)), 2.0);
        float starWake = 0.24 + 0.96 * lightWave;
        vec3 sCol = mix(vec3(0.86, 0.96, 1.0), spectrum(hS.x * 2.0 + tiltAngle * 0.65), 0.50);
        orbAccum += sCol * star * starWake * 1.38;
      }
      col += orbAccum * galaxyZone * 0.82 * fx;
      col += mix(vec3(0.84, 0.94, 1.0), nebulaA, 0.45) * edgeMag * galaxyZone * (0.16 + 0.32 * lightWave) * fx;
      col += vec3(0.76, 0.90, 1.0) * ggxSpec(N, V, L1, 0.22) * 0.16 * galaxyZone * fx;
      col += mix(vec3(0.62, 0.84, 1.0), spectrum(waveCoord * 0.65), 0.45) * rimBevel * (0.50 + 0.45 * lightWave) * fx;
      col += vec3(0.42, 0.64, 0.96) * outerBorder * ggxSpec(N0, V, L1, 0.30) * 0.08;
    }
    else if (uFinish == 4) {
      float cR = 0.788;
      float sR = 0.616;
      vec2 rUv = mat2(cR, -sR, sR, cR) * (aspUv - vec2(0.5, 0.698));
      float tiltRoll = tiltAngle * 4.5 + ndv * 2.8;
      float sCurve = 1.65 * sin(rUv.y * 6.8 + 0.52 * cos(rUv.x * 4.8));
      float wavePhase1 = rUv.x * 23.0 + sCurve + tiltRoll;
      float wavePhase2 = rUv.x * 46.0 + sCurve * 1.92 - tiltRoll * 0.48;
      float sin1 = sin(wavePhase1);
      float cos1 = cos(wavePhase1);
      float ridge1 = pow(0.5 + 0.5 * sin1, 4.2);
      float ridgeSharp = pow(0.5 + 0.5 * sin1, 12.0);
      float ridge2 = pow(0.5 + 0.5 * sin(wavePhase2), 5.6) * 0.40;
      float valley = pow(0.5 - 0.5 * sin1, 1.8);
      float lightEnvelope = 0.46 + 0.54 * exp(-pow(sin((uv.x * 0.85 + uv.y * 0.52 + tiltAngle * 0.58) * PI), 2.0) * 2.0);
      float dWaveX = cos1 * 0.36;
      float dWaveY = cos1 * 1.65 * cos(rUv.y * 6.8) * 0.14;
      vec2 nWave = mat2(cR, sR, -sR, cR) * vec2(dWaveX, dWaveY);
      vec3 N = normalize(N0 + T * (nWave.x + sobelXY.x * 0.24) + B * (nWave.y + sobelXY.y * 0.24));
      float surgeZone = clamp(artMask * 1.04 + frameMask * 1.10, 0.0, 1.0) * innerPlayfield;
      surgeZone *= (1.0 - textProtect * 0.90) * (1.0 - inkProtect * 0.98);
      vec3 prism = spectrum(wavePhase1 * 0.12 + rUv.y * 0.65 + tiltAngle * 0.42);
      vec3 liquidChrome = vec3(0.88, 0.94, 1.0);
      vec3 liquidBand = mix(liquidChrome, prism, mix(0.62, 0.82, uStudioMode));
      float spec1 = ggxSpec(N, V, L1, 0.14);
      float spec2 = ggxSpec(N, V, L2, 0.18);
      col *= mix(1.0, 0.66 + 0.34 * ridge1, surgeZone * clamp(fx * 0.62, 0.0, 0.82));
      float grateShimmer = 0.78 + 0.44 * fineGrate.x;
      vec3 artTint = mix(vec3(1.0), albedo * 1.24 + 0.38, artMask * 0.38);
      vec3 surgeCol = liquidBand * artTint * (ridge1 * 0.68 + ridge2 * 0.42) * lightEnvelope * grateShimmer;
      surgeCol += mix(vec3(0.98, 0.99, 1.0), prism, 0.24) * ridgeSharp * 0.62 * lightEnvelope;
      surgeCol += liquidBand * (spec1 * 0.32 + spec2 * 0.20);
      surgeCol += mix(vec3(1.0), prism, 0.45) * edgeMag * (0.18 + 0.44 * ridge1);
      surgeCol += vec3(0.02, 0.10, 0.22) * valley * 0.14;
      col += surgeCol * surgeZone * 0.78 * fx;
      col += mix(liquidChrome, prism, 0.42) * rimBevel * (0.56 + 0.44 * lightEnvelope) * fx;
      col += liquidBand * ridge1 * textProtect * (1.0 - darkInk) * 0.028 * fx;
      col += vec3(0.86, 0.93, 1.0) * outerBorder * ggxSpec(N0, V, L1, 0.28) * 0.09;
    }
    else if (uFinish == 5) {
      vec4 vor1 = voronoiFacet(aspUv * 7.6 + vec2(2.3, 1.7));
      vec3 cellHash1 = hash32(vor1.xy + 19.4);
      vec4 vor2 = voronoiFacet(aspUv * 16.8 + vec2(11.1, 6.4));
      vec3 cellHash2 = hash32(vor2.xy + 73.1);
      vec2 tilt1 = (cellHash1.xy - 0.5) * 1.60;
      float shardAng = cellHash1.z * 6.28318;
      vec2 shardDir = vec2(cos(shardAng), sin(shardAng));
      float shardGrate = 0.5 + 0.5 * sin(dot(aspUv, shardDir) * 240.0 + tiltAngle * 9.0 + cellHash1.x * 12.0);
      vec3 facetN1 = normalize(N0 + T * (tilt1.x + sobelXY.x * 0.18) + B * (tilt1.y + sobelXY.y * 0.18));
      vec2 tilt2 = (cellHash2.xy - 0.5) * 1.70;
      vec3 facetN2 = normalize(N0 + T * tilt2.x + B * tilt2.y);
      float rawF1 = pow(max(dot(facetN1, H1), 0.0), 42.0) * 2.35
                  + pow(max(dot(facetN1, H2), 0.0), 44.0) * 1.50
                  + pow(max(dot(facetN1, H3), 0.0), 48.0) * 0.95;
      float flash1 = smoothstep(0.18, 1.15, rawF1) * min(rawF1, 1.45);
      float rawF2 = pow(max(dot(facetN2, H1), 0.0), 56.0) * 2.30
                  + pow(max(dot(facetN2, H2), 0.0), 52.0) * 1.45;
      float flash2 = smoothstep(0.22, 1.10, rawF2) * min(rawF2, 1.35);
      float facetShade = 0.80 + 0.30 * clamp(dot(facetN1, L1), 0.0, 1.0);
      vec3 shardHue1 = spectrum(cellHash1.z * 2.9 + tiltAngle * 0.55 + dot(facetN1, V) * 0.90);
      vec3 shardHue2 = spectrum(cellHash2.z * 3.5 - tiltAngle * 0.58 + 0.35);
      float seam1 = smoothstep(0.028, 0.0, vor1.z);
      float seam2 = smoothstep(0.022, 0.0, vor2.z) * 0.30;
      float shardZone = clamp(artMask * 1.04 + frameMask * 1.08, 0.0, 1.0) * innerPlayfield;
      shardZone *= (1.0 - textProtect * 0.92) * (1.0 - inkProtect * 0.98);
      col *= mix(1.0, facetShade * 0.82, shardZone * clamp(fx * 0.54, 0.0, 0.72));
      vec3 jewel1 = shardHue1 * mix(vec3(0.95), albedo * 1.32 + 0.16, artMask * 0.78);
      vec3 crystal = jewel1 * (0.015 + flash1 * 0.66) * (0.64 + 0.72 * shardGrate);
      crystal += mix(vec3(1.0, 0.99, 0.97), shardHue1, 0.38) * pow(clamp(flash1 * 0.56, 0.0, 1.0), 3.2) * 0.42;
      crystal += (shardHue2 * (albedo * 1.15 + 0.20)) * flash2 * 0.52 * step(0.48, cellHash2.z);
      crystal += mix(vec3(0.95, 0.98, 1.0), shardHue1, 0.46) * (seam1 * (0.20 + 0.68 * clamp(flash1, 0.0, 1.0)) + seam2 * 0.14);
      crystal += mix(vec3(1.0), shardHue1, 0.52) * edgeMag * (0.16 + 0.40 * clamp(flash1, 0.0, 1.0));
      col += crystal * shardZone * 0.84 * fx;
      col += mix(vec3(0.94, 0.97, 1.0), spectrum(uv.x + uv.y + tiltAngle * 0.8), 0.52) * rimBevel * 0.72 * fx;
      col += shardHue1 * (0.010 + 0.032 * clamp(flash1, 0.0, 1.0)) * textProtect * (1.0 - darkInk) * fx;
      col += vec3(0.88, 0.92, 1.0) * outerBorder * ggxSpec(N0, V, L1, 0.30) * 0.08;
    }
    else if (uFinish == 6) {
      vec2 hc = vec2(uHaloCenter.x, uHaloCenter.y * 1.396);
      vec2 rel = aspUv - hc;
      vec2 ellip = vec2(rel.x * 1.12, rel.y * 0.88);
      float rDist = length(ellip);
      float ang = atan(ellip.y, ellip.x);
      float swirl = 0.046 * sin(ang * 3.0 + rDist * 7.6) + 0.022 * cos(ang * 5.0 - rDist * 9.4);
      float ringPhase = (rDist + swirl) * 58.0 - tiltAngle * 5.4 - ndv * 4.0;
      float ringWave = sin(ringPhase);
      float ringCrest = pow(0.5 + 0.5 * ringWave, 3.6);
      float ringPeak  = pow(0.5 + 0.5 * ringWave, 10.0);
      float ringFine  = pow(0.5 + 0.5 * sin(ringPhase * 2.0 + 1.0), 4.6) * 0.36;
      float lobe = 0.38 + 0.62 * exp(-pow(sin((uv.x * 0.82 - uv.y * 0.55 + tiltAngle * 0.64) * PI), 2.0) * 2.2);
      vec2 radDir = normalize(ellip + vec2(1e-4));
      float ringSlope = cos(ringPhase) * 0.30;
      vec3 N = normalize(N0 + T * (radDir.x * ringSlope + sobelXY.x * 0.36) + B * (radDir.y * ringSlope + sobelXY.y * 0.36));
      float oilZone = clamp(artMask * 1.04 + frameMask * 1.12, 0.0, 1.0) * innerPlayfield;
      oilZone *= (1.0 - textProtect * 0.92) * (1.0 - inkProtect * 0.98);
      float filmT = rDist * 2.25 + (1.0 - ndv) * 1.45 + tiltAngle * 0.54 + edgeMag * 0.28 + 0.06;
      vec3 oilCol = oilSlickSpectrum(filmT);
      vec3 oilCol2 = oilSlickSpectrum(filmT + 0.36);
      col *= mix(1.0, 0.56 + 0.30 * ringCrest, oilZone * clamp(fx * 0.72, 0.0, 0.84));
      float specCoat1 = ggxSpec(N, V, L1, 0.11);
      float specCoat2 = ggxSpec(N, V, L2, 0.15);
      float specCoat3 = ggxSpec(N, V, L3, 0.17);
      float grateSpark = 0.76 + 0.48 * fineGrate.x;
      vec3 haloGlow = oilCol * (ringCrest * 0.76 + ringFine * 0.44) * lobe * grateSpark;
      haloGlow += mix(vec3(0.95, 1.0, 0.98), oilCol, 0.42) * ringPeak * 0.48 * lobe;
      haloGlow += oilCol2 * (0.10 + 0.40 * fresnel) * lobe;
      haloGlow += mix(oilCol, vec3(0.94, 1.0, 0.98), 0.32) * (specCoat1 * 0.32 + specCoat2 * 0.20 + specCoat3 * 0.14);
      haloGlow += oilCol * edgeMag * (0.30 + 0.52 * ringCrest) * lobe;
      col += haloGlow * oilZone * 0.78 * fx;
      col += mix(oilCol, vec3(0.90, 0.98, 0.96), 0.30) * rimBevel * (0.58 + 0.42 * lobe) * fx;
      col += oilSlickSpectrum(filmT + 0.2) * outerBorder * ggxSpec(N0, V, L1, 0.18) * 0.14 * fx;
      col += oilCol * ringCrest * textProtect * (1.0 - darkInk) * 0.024 * fx;
    }
    else if (uFinish == 7) {
      vec2 gUv = aspUv - vec2(0.5, 0.698);
      float gA = sin((gUv.x * 165.0 + gUv.y * 110.0) + 2.4 * sin(gUv.y * 28.0));
      float gB = sin((gUv.x * 165.0 - gUv.y * 110.0) + 2.4 * sin(gUv.x * 28.0));
      float gWeave = (gA * 0.5 + 0.5) * 0.55 + (gB * 0.5 + 0.5) * 0.45;
      float gRidge = pow(gWeave, 3.2);
      float gSlope = (cos((gUv.x * 165.0 + gUv.y * 110.0)) - cos((gUv.x * 165.0 - gUv.y * 110.0))) * 0.12;
      float frameBevel = smoothstep(0.05, 0.34, edgeMag) * frameMask;
      float brush = (vnoise(vec2(aspUv.x * 280.0, aspUv.y * 42.0)) - 0.5) * 0.05;
      vec2 nArt = vec2(gSlope * 0.55, -gSlope * 0.55) + sobelXY * 0.24;
      vec2 nFrame = sobelXY * 0.86 + vec2(brush, -brush * 0.5);
      vec2 nComb = mix(nArt, nFrame, frameMask);
      vec3 N = normalize(N0 + T * nComb.x + B * nComb.y);
      float goldMask = clamp(frameMask * 1.12 + frameBevel * 0.52, 0.0, 1.0) * innerPlayfield * (1.0 - textProtect * 0.92) * (1.0 - darkInk * 0.88);
      vec3 shadowGold = vec3(0.14, 0.065, 0.008);
      vec3 midGold    = vec3(0.76, 0.46, 0.055);
      vec3 brightGold = vec3(0.98, 0.68, 0.14);
      vec3 specGold   = vec3(1.00, 0.88, 0.48);
      float gSpec1 = ggxSpec(N, V, L1, 0.16);
      float gSpec2 = ggxSpec(N, V, L2, 0.22);
      float gSpec3 = ggxSpec(N, V, L3, 0.20);
      float goldSweep = 0.5 + 0.5 * sin((uv.x * 1.55 + uv.y * 0.86 + tiltAngle * 1.24) * PI);
      float bevelRelief = clamp(dot(N, L1) * 0.92 + 0.24, 0.16, 1.25);
      vec3 gildedFrame = mix(shadowGold, midGold, clamp(luma * 0.74 + 0.18, 0.0, 1.0));
      gildedFrame *= (0.48 + 0.76 * goldSweep) * bevelRelief;
      gildedFrame += brightGold * (gSpec1 * 0.38 + gSpec2 * 0.24 + gSpec3 * 0.18) * mix(0.92, 1.26, uStudioMode);
      gildedFrame += specGold * frameBevel * (0.42 + 0.88 * pow(max(dot(N, H1), 0.0), 4.2)) * fx;
      gildedFrame += midGold * fresnel * 0.28;
      float goldTextDark = smoothstep(0.24, 0.04, luma) * (1.0 - artMask);
      gildedFrame *= (1.0 - goldTextDark * 0.90);
      col = mix(col, gildedFrame, goldMask * clamp(0.78 + 0.20 * uEffectIntensity, 0.0, 0.96));
      float artZone = artMask * (1.0 - goldMask * 0.80);
      vec3 guillocheCol = mix(specGold, mix(brightGold, spectrum(gUv.x * 1.4 + gUv.y * 1.1 + tiltAngle * 0.72), 0.22), 0.55);
      float gWave = 0.20 + 0.80 * exp(-pow(sin((uv.x * 1.08 + uv.y * 0.64 + tiltAngle * 0.96) * PI), 2.0) * 2.6);
      col *= mix(1.0, 0.82, artZone * clamp(fx * 0.44, 0.0, 0.60));
      col += guillocheCol * gRidge * artZone * gWave * 0.36 * fx;
      col += mix(brightGold, specGold, 0.45) * artZone * (gSpec1 * 0.20 + gSpec2 * 0.12) * fx;
      col += specGold * edgeMag * artZone * (0.18 + 0.30 * gWave) * fx;
      float innerGoldLine = outerBorder * smoothstep(0.032, 0.044, min(edgeBox.x, edgeBox.y)) * bottomCollector;
      col += midGold * innerGoldLine * (0.50 + 0.58 * goldSweep) * fx;
      col += mix(brightGold, specGold, 0.60) * rimBevel * (0.65 + 0.45 * goldSweep) * fx;
      col += vec3(0.94, 0.78, 0.38) * textProtect * (1.0 - darkInk) * 0.022;
    }
    else if (uFinish == 8) {
      // FINISH 8: NEON INK (Kamigawa / LCI / MH3 / FIN Fluorescent Contour Foil)
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.42) + B * (sobelXY.y * 0.42));
      float neonZone = clamp(artMask * 1.06 + frameMask * 1.12, 0.0, 1.0) * innerPlayfield;
      neonZone *= (1.0 - textProtect * 0.88) * (1.0 - inkProtect * 0.96);
      vec3 neonHue = uNeonRainbow > 0.5
        ? spectrum(uv.x * 1.25 + uv.y * 0.85 + tiltAngle * 0.65)
        : uNeonColor;
      // Deep matte-obsidian substrate makes fluorescent contours blaze like ink under UV
      col *= mix(1.0, 0.36 + 0.34 * smoothstep(0.18, 0.82, luma), neonZone * clamp(fx * 0.85, 0.0, 0.92));
      float inkLine = smoothstep(0.08, 0.54, edgeMag) + smoothstep(0.62, 0.94, luma) * 0.42;
      float pulse = 0.72 + 0.28 * sin((uv.x * 2.1 - uv.y * 1.4 + tiltAngle * 1.6) * PI);
      float specCoat = ggxSpec(N, V, L1, 0.16) * 0.32 + ggxSpec(N, V, L2, 0.22) * 0.18;
      col += neonHue * inkLine * neonZone * (0.95 + 0.55 * pulse) * fx;
      col += mix(neonHue, vec3(1.0), 0.38) * pow(clamp(edgeMag * 1.35, 0.0, 1.0), 2.2) * neonZone * 0.72 * fx;
      col += neonHue * specCoat * neonZone * 0.85 * fx;
      col += neonHue * rimBevel * (0.72 + 0.38 * pulse) * fx;
      col += neonHue * outerBorder * ggxSpec(N0, V, L1, 0.24) * 0.16 * fx;
    }
    else if (uFinish == 9) {
      // FINISH 9: PATTERN-STAMPED WATERMARK FOIL (Real Seamless Canvas-Baked Glyphs)
      // 0: Step-and-Compleat (Diagonal Phyrexian Phi), 1: Mana Foil (Real WUBRG Icons),
      // 2: Dragonscale (Overlapping Scallops), 3: Chocobo Track (Alternating Tracks),
      // 4: Singularity (Gravitational Vortex), 5: Shattered Gold Vault (Filigree)
      vec2 patUv = (uPatternKind == 4)
        ? uv
        : (uPatternKind == 2 ? aspUv * 2.15 : aspUv * 1.85);
      vec4 patSample = texture2D(uPatternTex, patUv);
      float motif = patSample.a;
      vec3 patGlyphTint = patSample.rgb;

      // Subtle normal emboss along the stamped varnish edges
      vec2 pEps = vec2(0.004, 0.004);
      float mxR = texture2D(uPatternTex, patUv + vec2(pEps.x, 0.0)).a;
      float mxU = texture2D(uPatternTex, patUv + vec2(0.0, pEps.y)).a;
      vec2 patGrad = vec2(mxR - motif, mxU - motif) * 2.2;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.24 + patGrad.x * 0.22 + fineGrate.y * 0.04) + B * (sobelXY.y * 0.24 + patGrad.y * 0.22 - fineGrate.y * 0.04));

      float patZone = clamp(artMask * 1.02 + frameMask * 1.06, 0.0, 1.0) * innerPlayfield;
      patZone *= (1.0 - textProtect * 0.90) * (1.0 - inkProtect * 0.96);
      float sweep = uv.x * 1.05 + uv.y * 0.72 + tiltAngle * 1.2;
      float lightBand = 0.22 + 0.78 * exp(-pow(sin(sweep * PI), 2.0) * 2.4);

      vec3 specShift = (uPatternKind == 0)
        ? mix(vec3(0.84, 0.88, 0.96), oilSlickSpectrum(sweep * 0.85 + ndv * 0.4), 0.55)
        : (uPatternKind == 1)
          ? mix(patGlyphTint, spectrum(sweep * 0.7 + ndv * 0.35), 0.42)
          : (uPatternKind == 2)
            ? mix(vec3(0.95, 0.68, 0.24), spectrum(sweep * 0.85 + patUv.y * 0.25), 0.52)
            : (uPatternKind == 3)
              ? mix(vec3(1.0, 0.86, 0.26), spectrum(sweep * 0.65), 0.28)
              : (uPatternKind == 4)
                ? mix(vec3(0.48, 0.24, 1.0), vec3(1.0, 0.62, 0.16), patSample.r)
                : mix(vec3(0.98, 0.80, 0.28), vec3(1.0, 0.95, 0.76), patSample.r);

      // Keep substrate deep and rich so artwork stays crisp and stamped varnish pops at grazing angles
      col *= mix(1.0, 0.76 + 0.16 * motif, patZone * clamp(fx * 0.55, 0.0, 0.72));
      float specP = ggxSpec(N, V, L1, 0.14) * 0.42 + ggxSpec(N, V, L2, 0.22) * 0.20;
      float foilBase = 0.09 * (0.45 + 0.55 * lightBand) * (0.72 + 0.48 * fineGrate.x);
      col += specShift * patZone * foilBase * mix(vec3(1.0), albedo * 1.2 + 0.14, 0.5) * fx;
      col += specShift * motif * patZone * (0.20 + 0.52 * lightBand) * (0.75 + 0.45 * fineGrate.x) * fx;
      col += mix(specShift, vec3(1.0), 0.30) * patZone * specP * (0.25 + 0.95 * motif) * fx;
      col += specShift * edgeMag * patZone * (0.14 + 0.24 * lightBand) * fx;
      col += mix(vec3(0.95, 0.97, 1.0), specShift, 0.55) * rimBevel * (0.48 + 0.42 * lightBand) * fx;
      col += specShift * textProtect * (1.0 - darkInk) * 0.015 * fx;
    }
    else if (uFinish == 10) {
      // FINISH 10: DOUBLE-RAINBOW SERIALIZED FOIL (Rich Saturated Dual Counter-Sweeping Prismatic Bands)
      float gPerturb = fineGrate.y * 0.08;
      vec3 N = normalize(N0 + T * (sobelXY.x * 0.30 + gPerturb) + B * (sobelXY.y * 0.30 - gPerturb * 0.8));
      float d1 = uv.x * 0.92 + uv.y * 0.52;
      float d2 = uv.x * 0.92 - uv.y * 0.52;
      vec3 r1 = spectrum(d1 * 2.25 + tiltAngle * 1.35 + ndv * 0.55);
      vec3 r2 = spectrum(d2 * 2.05 - tiltAngle * 1.20 + 0.45);
      float b1 = exp(-pow(sin((d1 * 2.15 + tiltAngle * 1.25) * PI), 2.0) * 3.4);
      float b2 = exp(-pow(sin((d2 * 1.95 - tiltAngle * 1.15 + 0.32) * PI), 2.0) * 3.6);
      float shadowRichness = mix(1.08, 0.62, smoothstep(0.08, 0.86, luma));
      float dblMask = foilRegion * mix(shadowRichness, 0.96, frameMask * 0.82);
      col *= mix(1.0, 0.66, clamp(dblMask * 0.72, 0.0, 0.76));
      float grateMod = 0.66 + 0.62 * fineGrate.x;
      vec3 dblCol = (r1 * (0.09 + 0.52 * b1) + r2 * (0.08 + 0.46 * b2)) * grateMod;
      col += dblCol * mix(vec3(0.88), albedo * 1.18 + 0.14, artMask * 0.62) * dblMask * (0.55 + 0.38 * fresnel) * fx;
      float s1 = ggxSpec(N, V, L1, 0.15);
      float s2 = ggxSpec(N, V, L2, 0.22);
      col += mix(r1, vec3(1.0, 0.98, 0.92), 0.24) * dblMask * (s1 * 0.28 + s2 * 0.16) * fx;
      col += mix(vec3(1.0), r1, 0.56) * edgeMag * dblMask * (0.20 + 0.36 * max(b1, b2)) * fx;
      col += mix(vec3(1.0, 0.92, 0.62), r1, 0.48) * rimBevel * (0.56 + 0.40 * max(b1, b2)) * fx;
      col += r1 * textProtect * (1.0 - darkInk) * 0.018 * fx;
    }

    // Border-aware outer rim catchlight (preserves White, Silver, Gold, and Black borders accurately)
    col += uBorderTint * outerBorder * ggxSpec(N0, V, L1, 0.34) * 0.08;

    if (uFinish > 0 && holoStamp > 0.04) {
      float stampPhase = uv.x * 26.0 + uv.y * 14.0 + tiltAngle * 3.0;
      vec3 stampRain = spectrum(stampPhase);
      float stampSpec = ggxSpec(N0, V, L1, 0.13) * 0.85 + 0.54;
      col = mix(col, col * 0.24 + stampRain * stampSpec * 0.94, holoStamp * 0.92);
    }

    if (uHasGlints > 0.5) {
      vec3 glintAccum = vec3(0.0);
      float finishShift = float(uFinish) * 0.46;
      float finishGlintMul = (uFinish == 2 || uFinish == 6) ? 0.82 : (uFinish == 4 ? 0.92 : 1.05);
      float glintScale = mix(0.95, 1.32, uStudioMode) * uEffectIntensity * finishGlintMul;
      for (int k = 0; k < 6; k++) {
        float fk = float(k);
        float peak = pow(max(0.0, cos(uTime + uLightSweep * 0.85 + fk * 1.05 - 1.55 + finishShift)), 4.6);
        if (peak > 0.04) {
          float gSize = (uFinish == 3 || uFinish == 1) ? 0.092 : 0.082;
          vec3 gTint = vec3(1.0, 0.98, 0.95);
          if (uFinish == 1)      gTint = mix(vec3(1.0), spectrum(fk * 0.23 + tiltAngle * 0.55), 0.38);
          else if (uFinish == 2) gTint = vec3(1.0, 0.88, 0.58);
          else if (uFinish == 3) gTint = mix(vec3(0.42, 0.94, 1.0), vec3(0.96, 0.56, 1.0), fract(fk * 0.43));
          else if (uFinish == 4) gTint = mix(vec3(0.92, 0.98, 1.0), spectrum(fk * 0.27 + tiltAngle * 0.48), 0.34);
          else if (uFinish == 5) gTint = mix(vec3(1.0), spectrum(fk * 0.31 - tiltAngle * 0.62), 0.46);
          else if (uFinish == 6) gTint = mix(vec3(0.35, 0.96, 0.76), vec3(0.98, 0.76, 0.28), fract(fk * 0.51));
          else if (uFinish == 7) gTint = vec3(1.0, 0.86, 0.40);
          else if (uFinish == 8) gTint = uNeonRainbow > 0.5 ? spectrum(fk * 0.29 + tiltAngle * 0.7) : uNeonColor;
          else if (uFinish == 9) gTint = mix(vec3(1.0, 0.95, 0.84), spectrum(fk * 0.21 + tiltAngle * 0.5), 0.42);
          else if (uFinish == 10) gTint = mix(vec3(1.0), spectrum(fk * 0.37 + tiltAngle * 0.85), 0.55);
          glintAccum += starGlintChromatic(uv, uAnchors[k], gSize, peak, gTint) * glintScale;
        }
      }
      col += glintAccum;
    }

    // Protected Serialized Plaque (lower-left corner of artwork frame, matching real WotC BRO/MOM/LTR/FDN stamps)
    // Shielded from foil washout so the jet-black plaque and 24k gold numerals stay razor-sharp.
    if (uHasSerial > 0.5) {
      float smx = smoothstep(0.086, 0.094, uv.x) * (1.0 - smoothstep(0.406, 0.414, uv.x));
      float smy = smoothstep(0.496, 0.504, uv.y) * (1.0 - smoothstep(0.562, 0.570, uv.y));
      float serialMask = smx * smy;
      if (serialMask > 0.001) {
        float plaqueGold = smoothstep(0.28, 0.68, luma);
        float plaqueSpec = ggxSpec(N0, V, L1, 0.14) * 0.55 + 0.16;
        vec3 plaqueCol = albedo + vec3(1.0, 0.88, 0.46) * plaqueGold * plaqueSpec;
        col = mix(col, plaqueCol, serialMask);
      }
    }

    col = col / (1.0 + max(col - 1.12, 0.0) * 0.44);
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

function buildCardTextures(
  img: HTMLImageElement,
  maxAnisotropy: number,
  borderColor: CardBorderColor,
  serialNumber: string | null | undefined,
): BakedCardMaps {
  const srcW = img.naturalWidth || img.width;
  const srcH = img.naturalHeight || img.height;
  const scale = Math.min(1, 520 / Math.max(1, srcH));
  const w = Math.max(64, Math.round(srcW * scale));
  const h = Math.max(90, Math.round(srcH * scale));
  const borderFill = BORDER_FILL_HEX[borderColor];

  const albedoCanvas = document.createElement("canvas");
  albedoCanvas.width = srcW;
  albedoCanvas.height = srcH;
  const aCtx = albedoCanvas.getContext("2d");
  if (aCtx) {
    aCtx.fillStyle = borderFill;
    aCtx.fillRect(0, 0, srcW, srcH);
    aCtx.drawImage(img, 0, 0, srcW, srcH);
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
  wCtx.fillStyle = borderFill;
  wCtx.fillRect(0, 0, w, h);
  wCtx.drawImage(img, 0, 0, w, h);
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

  let stampLumaSum = 0;
  let stampCount = 0;
  const sx0 = Math.floor(0.465 * w);
  const sx1 = Math.floor(0.535 * w);
  const sy0 = Math.floor(0.916 * h);
  const sy1 = Math.floor(0.944 * h);
  for (let y = sy0; y <= sy1; y += 1) {
    for (let x = sx0; x <= sx1; x += 1) {
      stampLumaSum += lumaArr[y * w + x] ?? 0;
      stampCount += 1;
    }
  }
  const hasHoloStamp = stampLumaSum / Math.max(1, stampCount) > 0.16;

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

      const artM = rectMask(u, vTop, 0.075, 0.925, 0.112, 0.56, 0.008);
      const rulesBoxM = rectMask(u, vTop, 0.074, 0.926, 0.628, 0.92, 0.009);
      const titleTextM = rectMask(u, vTop, 0.078, 0.84, 0.054, 0.098, 0.007);
      const typeTextM = rectMask(u, vTop, 0.078, 0.84, 0.571, 0.612, 0.007);
      const textProtectM = Math.min(
        1,
        Math.max(rulesBoxM, titleTextM * 0.72, typeTextM * 0.72),
      );

      const innerFrameArea = rectMask(u, vTop, 0.041, 0.959, 0.03, 0.932, 0.007);
      const setSymbolM = rectMask(u, vTop, 0.855, 0.935, 0.566, 0.618, 0.008);
      const bottomCut = 1 - smoothstep(0.922, 0.936, vTop);
      let frameM =
        innerFrameArea * bottomCut * (1 - artM) * (1 - rulesBoxM * 0.97);
      frameM = Math.max(frameM, setSymbolM * 0.95);
      const artOuterBevel =
        rectMask(u, vTop, 0.06, 0.94, 0.1, 0.571, 0.005) * (1 - artM);
      const rulesOuterBevel =
        rectMask(u, vTop, 0.06, 0.94, 0.616, 0.93, 0.005) * (1 - rulesBoxM);
      frameM = Math.min(
        1,
        Math.max(frameM, artOuterBevel * 0.96, rulesOuterBevel * 0.96),
      );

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

      const tl = lumaArr[ym1 * w + xm1] ?? 0;
      const tc = lumaArr[ym1 * w + x] ?? 0;
      const tr = lumaArr[ym1 * w + xp1] ?? 0;
      const ml = lumaArr[y * w + xm1] ?? 0;
      const mr = lumaArr[y * w + xp1] ?? 0;
      const bl = lumaArr[yp1 * w + xm1] ?? 0;
      const bc = lumaArr[yp1 * w + x] ?? 0;
      const br = lumaArr[yp1 * w + xp1] ?? 0;

      const sobelScale = 1 - rulesBoxM * 0.85;
      const gx = (-tl + tr - 2 * ml + 2 * mr - bl + br) * sobelScale;
      const gy = (-tl - 2 * tc - tr + bl + 2 * bc + br) * sobelScale;
      const mag = Math.min(1, Math.sqrt(gx * gx + gy * gy) * 1.45);
      const nx = Math.max(-1, Math.min(1, gx * 1.65));
      const ny = Math.max(-1, Math.min(1, -gy * 1.65));
      const grain =
        (((x * 374761393 + y * 668265263) ^ (x * y)) >>> 0) / 4294967295;

      normalBytes[dstIdx] = Math.round((nx * 0.5 + 0.5) * 255);
      normalBytes[dstIdx + 1] = Math.round((ny * 0.5 + 0.5) * 255);
      normalBytes[dstIdx + 2] = Math.round(mag * 255);
      normalBytes[dstIdx + 3] = Math.round(grain * 255);
    }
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
 * Mounts the approved WebGL2 11-treatment MTG foil shader into `host`.
 * Supports all 8 core finishes plus Neon Ink, Pattern-Stamped Foils,
 * Double-Rainbow + Serialized plaque, border-color awareness, and square corners.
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
  let renderer: THREE.WebGLRenderer;
  try {
    renderer = new THREE.WebGLRenderer({
      antialias: true,
      alpha: true,
      powerPreference: "high-performance",
    });
  } catch {
    return null;
  }

  let disposed = false;
  let rafId = 0;
  let currentFinish: FoilFinishId = options.finish;
  let currentNeon: NeonInkColor = options.neonColor ?? "pink";
  let currentPattern: PatternFoilKind = options.patternKind ?? "mana_foil";
  const borderColor: CardBorderColor = options.borderColor ?? "black";
  let targetX = 0;
  let targetY = 0;
  let hovering = false;

  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const width = Math.max(180, host.clientWidth || 268);
  const height = Math.max(180, host.clientHeight || Math.round((width * 88) / 63));
  renderer.setPixelRatio(dpr);
  renderer.setSize(width, height, false);
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.0;
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  if (options.canvasClassName) {
    renderer.domElement.className = options.canvasClassName;
  }
  host.appendChild(renderer.domElement);

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(28, width / height, 0.1, 20);
  // Analytic framing for CARD_H=1.396 at fov=28° with clearance for max ±16° tilt.
  camera.position.set(0, 0, 3.3);

  const geometry = createCardGeometry(Boolean(options.squareCorners));
  const neonRgb = NEON_RGB[currentNeon];
  const borderRgb = BORDER_TINT_VEC[borderColor];
  let patternTex = createPatternFoilTexture(currentPattern);
  const uniforms = {
    uCardTex: { value: null as THREE.Texture | null },
    uMaskTex: { value: null as THREE.Texture | null },
    uNormalTex: { value: null as THREE.Texture | null },
    uPatternTex: { value: patternTex as THREE.Texture | null },
    uFinish: { value: SHADER_INDEX[currentFinish] },
    uTime: { value: 0 },
    uTiltX: { value: 0 },
    uTiltY: { value: 0 },
    uEffectIntensity: { value: 0.78 },
    uStudioMode: { value: 0.25 },
    uLightSweep: { value: 0.15 },
    uLight1: { value: new THREE.Vector3(1.6, 2.2, 2.8) },
    uLight2: { value: new THREE.Vector3(-2.1, 1.4, 2.2) },
    uLight3: { value: new THREE.Vector3(0.4, -1.8, 2.4) },
    uHaloCenter: { value: new THREE.Vector2(0.5, 0.67) },
    uAnchors: { value: DEFAULT_ANCHORS },
    uHasGlints: { value: currentFinish === "nonfoil" ? 0.0 : 1.0 },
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

  const renderFrame = (now: number, allowSchedule = true): void => {
    if (disposed) return;
    const t = (now - start) * 0.001;
    uniforms.uFinish.value = SHADER_INDEX[currentFinish];
    uniforms.uHasGlints.value = currentFinish === "nonfoil" ? 0.0 : 1.0;
    const activeNeon = NEON_RGB[currentNeon];
    uniforms.uNeonColor.value.set(activeNeon[0], activeNeon[1], activeNeon[2]);
    uniforms.uNeonRainbow.value =
      currentNeon === "rainbow" || currentNeon === "multicolor" ? 1.0 : 0.0;
    uniforms.uPatternKind.value = PATTERN_INDEX[currentPattern];

    const idleX = reducedMotion ? 0 : Math.sin(t * 0.85) * 0.14;
    const idleY = reducedMotion ? 0 : Math.cos(t * 0.65) * 0.22;
    const desiredX = hovering ? targetX : idleX;
    const desiredY = hovering ? targetY : idleY;
    curX += (desiredX - curX) * (reducedMotion ? 0.5 : 0.12);
    curY += (desiredY - curY) * (reducedMotion ? 0.5 : 0.12);

    mesh.rotation.x = curX * 0.22;
    mesh.rotation.y = curY * 0.28;
    uniforms.uTime.value = reducedMotion ? 0.8 : t * 1.45;
    uniforms.uTiltX.value = curX;
    uniforms.uTiltY.value = curY;
    uniforms.uLightSweep.value = reducedMotion
      ? curY * 1.2 + 0.2
      : curY * 1.2 + Math.sin(t * 0.7) * 0.35;

    const sweep = uniforms.uLightSweep.value;
    uniforms.uLight1.value.set(
      Math.sin(sweep * 1.1) * 2.2 + 0.8,
      2.1 + curX * 1.2,
      2.8,
    );
    renderer.render(scene, camera);
    if (allowSchedule && !reducedMotion) {
      rafId = window.requestAnimationFrame((nextNow) => renderFrame(nextNow, true));
    }
  };

  let resizeObserver: ResizeObserver | null = null;
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      if (disposed) return;
      const rect = entries[0]?.contentRect;
      if (!rect || rect.width < 16 || rect.height < 16) return;
      camera.aspect = rect.width / rect.height;
      camera.updateProjectionMatrix();
      renderer.setSize(Math.round(rect.width), Math.round(rect.height), false);
      if (reducedMotion && baked) renderFrame(performance.now(), false);
    });
    resizeObserver.observe(host);
  }

  const img = new Image();
  img.crossOrigin = "anonymous";
  img.decoding = "async";
  img.onload = () => {
    if (disposed) return;
    try {
      baked = buildCardTextures(
        img,
        renderer.capabilities.getMaxAnisotropy(),
        borderColor,
        options.serialNumber,
      );
      uniforms.uCardTex.value = baked.cardTex;
      uniforms.uMaskTex.value = baked.maskTex;
      uniforms.uNormalTex.value = baked.normalTex;
      options.onReady?.();
      window.cancelAnimationFrame(rafId);
      rafId = window.requestAnimationFrame((now) => renderFrame(now, true));
    } catch {
      // Cross-origin canvas read blocked; caller keeps CSS fallback visible.
    }
  };
  img.src = options.url;

  return {
    setFinish: (
      next: FoilFinishId,
      extra?: { neonColor?: NeonInkColor; patternKind?: PatternFoilKind },
    ) => {
      currentFinish = next;
      if (extra?.neonColor) currentNeon = extra.neonColor;
      if (extra?.patternKind && extra.patternKind !== currentPattern) {
        currentPattern = extra.patternKind;
        const nextTex = createPatternFoilTexture(currentPattern);
        patternTex.dispose();
        patternTex = nextTex;
        uniforms.uPatternTex.value = patternTex;
      }
      if (reducedMotion && baked && !disposed) {
        renderFrame(performance.now(), false);
      }
    },
    setPointer: (x: number, y: number, isHovering: boolean) => {
      targetX = x;
      targetY = y;
      hovering = isHovering;
      if (reducedMotion && baked && !disposed) {
        renderFrame(performance.now(), false);
      }
    },
    dispose: () => {
      disposed = true;
      window.cancelAnimationFrame(rafId);
      resizeObserver?.disconnect();
      resizeObserver = null;
      img.onload = null;
      img.onerror = null;
      img.src = "";
      baked?.cardTex.dispose();
      baked?.maskTex.dispose();
      baked?.normalTex.dispose();
      patternTex.dispose();
      geometry.dispose();
      material.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
      renderer.domElement.remove();
    },
  };
}
