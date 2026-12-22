import * as THREE from "three";

/**
 * Physical card departures on the tabletop.
 *
 * - `rip`: a destroyed card lifts, flexes and tears in two along a jagged seam
 *   that zips from edge to edge; the halves curl and peel apart with paper
 *   scraps and fade out. Real lit, shadowed, double-sided vertex-deformed paper.
 * - `burn`: an exiled card ignites at a corner; a wavy combustion front sweeps
 *   across while the paper ahead of it curls up, scorches, chars and glows,
 *   with soft flame tongues, smoke, embers and warm pooled firelight.
 * - `hand` / `library`: the real card mesh glides home (the library tuck flips
 *   face down mid-air and settles onto the deck).
 *
 * Every program and light is mounted up front so a departure never relinks a
 * shader. The manager is strictly event-driven and idles with zero work.
 */

export type DepartureKind = "rip" | "burn" | "hand" | "library";

/** Seconds from a departure's start to its signature moment (tear, ignition, lift, landing). */
export const DEPARTURE_ACCENT: Readonly<Record<DepartureKind, number>> = {
  rip: 0.16,
  burn: 0.06,
  hand: 0,
  library: 0.6,
};

/** Seconds from a departure's start until all of its visuals are gone. */
export const DEPARTURE_DURATION: Readonly<Record<DepartureKind, number>> = {
  rip: 1.55,
  burn: 1.8,
  hand: 0.62,
  library: 0.8,
};

/** Widest start spread across a multi-card departure (board wipe sweep). */
export const DEPARTURE_SWEEP_SECONDS = 0.22;
const STAGGER_STEP = 0.075;

/** Start offsets (seconds) for `count` cards leaving together, in sweep order. */
export function departureStagger(count: number): number[] {
  const n = Math.max(0, Math.floor(count));
  if (n === 0) return [];
  if (n === 1) return [0];
  const spread = Math.min(DEPARTURE_SWEEP_SECONDS, STAGGER_STEP * (n - 1));
  return Array.from({ length: n }, (_, i) => (spread * i) / (n - 1));
}

export type DepartureTiming = {
  kind: DepartureKind;
  /** Seconds until the card starts to move. */
  start: number;
  /** Seconds until its signature moment; audio lands here. */
  accent: number;
  /** Seconds until it is fully gone. */
  end: number;
};

/**
 * Shared timeline for a group of departures in sweep order. The scene and the
 * audio both read it, so the rip lands on the tear and the thock on the deck.
 */
export function departureSchedule(kinds: readonly DepartureKind[], speed = 1): DepartureTiming[] {
  const scale = Number.isFinite(speed) && speed > 0 ? speed : 1;
  return departureStagger(kinds.length).map((offset, i) => {
    const kind = kinds[i]!;
    const start = offset * scale;
    return {
      kind,
      start,
      accent: start + DEPARTURE_ACCENT[kind] * scale,
      end: start + DEPARTURE_DURATION[kind] * scale,
    };
  });
}

/** Seconds the card takes to clear the table (lift ends, tear begins). */
const RIP_LIFT = DEPARTURE_ACCENT.rip;
const RIP_TEAR = 0.42;
const RIP_TEAR_END = RIP_LIFT + RIP_TEAR;
const RIP_FADE_START = 1.08;
const BURN_IGNITE = DEPARTURE_ACCENT.burn;
const BURN_SWEEP = 1.12;
const BURN_END = BURN_IGNITE + BURN_SWEEP;
const LIBRARY_LAND = DEPARTURE_ACCENT.library / DEPARTURE_DURATION.library;

const SHEET_SEG_X = 26;
const SHEET_SEG_Y = 36;
const FIRE_LIGHT_COUNT = 2;
const FIRE_HEX = 0xff8a3c;
const PAPER_CORE_HEX = 0xf3eee3;
const MAX_FLAMES = 360;
const MAX_SMOKE = 128;
const MAX_EMBERS = 260;
const MAX_SHREDS = 180;
const WORLD_UP = new THREE.Vector3(0, 1, 0);

export type DeparturePose = {
  position: THREE.Vector3;
  quaternion: THREE.Quaternion;
  scale: number;
};

/** Everything needed to rebuild the card as deformable paper on its exact pose. */
export type DepartureSheet = DeparturePose & {
  /** Full sheet extents (sleeve or bare card), local units. */
  width: number;
  height: number;
  /** Printed face extents, centred on the sheet. */
  faceWidth: number;
  faceHeight: number;
  corner: number;
  faceMap: THREE.Texture | null;
  faceTint: THREE.Color;
  backMap: THREE.Texture | null;
  backTint: THREE.Color;
  /** Colour between the face and the sheet edge (sleeve stock). */
  border: THREE.Color;
};

/** The real lit card mesh flying home. */
export type DepartureGlide = {
  group: THREE.Group;
  thickness: number;
  from: DeparturePose;
  to: DeparturePose;
  /** Flat, untapped orientation at the source (for the lift-off). */
  untapped: THREE.Quaternion;
  /** Flip face down about the long axis on the way (library tuck). */
  flip: boolean;
  /** Arc peak above the straight path, world units. */
  arc: number;
  /** Called once the card has arrived; the scene disposes it. */
  release(): void;
};

export type DepartureRequest =
  | { kind: "rip"; sheet: DepartureSheet; delay: number; seed: number }
  | { kind: "burn"; sheet: DepartureSheet; delay: number; seed: number }
  | { kind: "hand"; glide: DepartureGlide; delay: number; seed: number }
  | { kind: "library"; glide: DepartureGlide; delay: number; seed: number };

// ---------------------------------------------------------------------------
// Shaders

const PAPER_COMMON = /* glsl */ `
uniform float uSwMode;
uniform float uSwHalf;
uniform vec2 uSwP0;
uniform vec2 uSwDir;
uniform float uSwLen;
uniform vec4 uSwJag;
uniform vec4 uSwFreq;
uniform vec3 uSwPhase;
uniform float uSwTip;
uniform float uSwBurn;
uniform vec2 uSwHalfSize;
uniform float uSwCorner;
uniform float uSwFade;
varying vec2 vSwLocal;
varying float vSwBurn;

float swHash(float n) { return fract(sin(n) * 43758.5453123); }
float swNoise1(float x) {
  float i = floor(x);
  float f = fract(x);
  return mix(swHash(i), swHash(i + 1.0), f * f * (3.0 - 2.0 * f));
}
float swHash2(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453123); }
float swNoise2(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(swHash2(i), swHash2(i + vec2(1.0, 0.0)), u.x),
             mix(swHash2(i + vec2(0.0, 1.0)), swHash2(i + vec2(1.0, 1.0)), u.x), u.y);
}
float swRoundRect(vec2 p, vec2 h, float r) {
  vec2 q = abs(p) - h + r;
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}
// x: progress along the tear (0..1), y: signed distance from the jagged seam.
vec2 swTear(vec2 p) {
  vec2 rel = p - uSwP0;
  float s = dot(rel, uSwDir) / uSwLen;
  vec2 n = vec2(-uSwDir.y, uSwDir.x);
  float jag = uSwJag.x * sin(6.2831853 * uSwFreq.x * s + uSwPhase.x)
            + uSwJag.y * sin(6.2831853 * uSwFreq.y * s + uSwPhase.y)
            + uSwJag.z * sin(6.2831853 * uSwFreq.z * s + uSwPhase.z);
  float fine = uSwJag.w * (swNoise1(s * 70.0 + uSwFreq.w) - 0.5)
             + uSwJag.w * 0.6 * (swNoise1(s * 210.0 + uSwFreq.w * 1.7) - 0.5);
  return vec2(s, dot(rel, n) - jag - fine);
}
// Discards paper that is gone; returns the fresh paper-core weight.
float swPaperMask(out float burnB) {
  burnB = 1.0;
  if (swRoundRect(vSwLocal, uSwHalfSize, uSwCorner) > 0.0) discard;
  float core = 0.0;
  if (uSwMode > 0.5) {
    vec2 sd = swTear(vSwLocal);
    float torn = step(sd.x, uSwTip);
    float side = uSwHalf * sd.y;
    // Loose fibres hang a hair over the fresh edge of each torn half.
    float fibre = torn * 0.024 * pow(swNoise1(sd.x * 260.0 + uSwHalf * 17.0 + uSwFreq.w), 3.0);
    if (side < -fibre) discard;
    float coreW = 0.02 + 0.03 * swNoise1(sd.x * 34.0 + uSwHalf * 5.0 + uSwFreq.w);
    core = torn * (1.0 - smoothstep(coreW * 0.5, coreW, side));
    // Stress whitening just ahead of the running tear.
    float ahead = sd.x - uSwTip;
    core = max(core, (1.0 - torn) * (1.0 - smoothstep(0.0, 0.06, ahead))
      * (1.0 - smoothstep(0.0, 0.007, abs(sd.y))) * 0.75);
  }
  if (uSwBurn > -1.0) {
    burnB = vSwBurn + 0.05 * (swNoise2(vSwLocal * 5.5) - 0.5)
      + 0.022 * (swNoise2(vSwLocal * 19.0) - 0.5) - uSwBurn;
    if (burnB < 0.0) discard;
  }
  return core;
}
`;

const PAPER_VERTEX = /* glsl */ `
attribute float aBurn;
uniform vec2 uSwHalfSize;
varying vec2 vSwLocal;
varying float vSwBurn;
`;

const PAPER_VERTEX_MAIN = /* glsl */ `
#include <begin_vertex>
vSwLocal = (uv - 0.5) * 2.0 * uSwHalfSize;
vSwBurn = aBurn;
`;

const PAPER_FRAGMENT_PARS = /* glsl */ `
uniform vec4 uSwFaceRect;
uniform vec3 uSwBorder;
uniform vec3 uSwFaceTint;
uniform vec3 uSwBackTint;
uniform vec3 uSwCore;
uniform sampler2D uSwBackMap;
uniform float uSwTime;
float swCharW = 0.0;
float swEmberW = 0.0;
`;

const PAPER_MAP = /* glsl */ `
float swB;
float swCore = swPaperMask(swB);
vec3 swTex;
if (gl_FrontFacing) {
  vec2 faceHalf = 0.5 * uSwFaceRect.zw;
  vec2 faceUv = (vSwLocal - uSwFaceRect.xy) / uSwFaceRect.zw;
  float inFace = step(swRoundRect(vSwLocal - (uSwFaceRect.xy + faceHalf), faceHalf, 0.11), 0.0);
  swTex = mix(uSwBorder, texture2D(map, clamp(faceUv, 0.0, 1.0)).rgb * uSwFaceTint, inFace);
} else {
  vec2 sheetUv = vSwLocal / (2.0 * uSwHalfSize) + 0.5;
  swTex = texture2D(uSwBackMap, vec2(1.0 - sheetUv.x, sheetUv.y)).rgb * uSwBackTint;
}
diffuseColor.rgb *= swTex;
if (uSwBurn > -1.0) {
  float scorch = 1.0 - smoothstep(0.05, 0.24, swB);
  swCharW = 1.0 - smoothstep(0.02, 0.085, swB);
  swEmberW = 1.0 - smoothstep(0.0, 0.03, swB);
  diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * vec3(0.56, 0.36, 0.17), scorch * 0.92);
  diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.028, 0.022, 0.019), swCharW);
}
diffuseColor.rgb = mix(diffuseColor.rgb, uSwCore, swCore);
`;

const PAPER_ROUGHNESS = /* glsl */ `
#include <roughnessmap_fragment>
roughnessFactor = mix(roughnessFactor, 0.96, swCharW);
`;

const PAPER_EMISSIVE = /* glsl */ `
#include <emissivemap_fragment>
if (uSwBurn > -1.0) {
  float flick = 0.72 + 0.28 * swNoise2(vSwLocal * 4.0 + vec2(uSwTime * 6.0, -uSwTime * 4.5));
  vec3 hot = mix(vec3(1.0, 0.22, 0.03), vec3(1.0, 0.62, 0.22), swEmberW * swEmberW);
  totalEmissiveRadiance += hot * swEmberW * flick * 6.0;
  float speck = smoothstep(0.8, 0.96, swNoise2(vSwLocal * 30.0 + vec2(uSwTime * 1.1, uSwTime * 0.7)))
    * swCharW * (1.0 - swEmberW);
  totalEmissiveRadiance += vec3(1.0, 0.32, 0.05) * speck * 2.6 * flick;
}
`;

const PAPER_DEPTH_MAIN = /* glsl */ `void main() {
  float swB;
  swPaperMask(swB);
  if (uSwFade > 0.0 && swHash2(floor(gl_FragCoord.xy)) < uSwFade) discard;
`;

type PaperUniforms = {
  uSwMode: THREE.IUniform<number>;
  uSwHalf: THREE.IUniform<number>;
  uSwP0: THREE.IUniform<THREE.Vector2>;
  uSwDir: THREE.IUniform<THREE.Vector2>;
  uSwLen: THREE.IUniform<number>;
  uSwJag: THREE.IUniform<THREE.Vector4>;
  uSwFreq: THREE.IUniform<THREE.Vector4>;
  uSwPhase: THREE.IUniform<THREE.Vector3>;
  uSwTip: THREE.IUniform<number>;
  uSwBurn: THREE.IUniform<number>;
  uSwHalfSize: THREE.IUniform<THREE.Vector2>;
  uSwCorner: THREE.IUniform<number>;
  uSwFade: THREE.IUniform<number>;
  uSwFaceRect: THREE.IUniform<THREE.Vector4>;
  uSwBorder: THREE.IUniform<THREE.Color>;
  uSwFaceTint: THREE.IUniform<THREE.Color>;
  uSwBackTint: THREE.IUniform<THREE.Color>;
  uSwCore: THREE.IUniform<THREE.Color>;
  uSwBackMap: THREE.IUniform<THREE.Texture>;
  uSwTime: THREE.IUniform<number>;
};

function paperUniforms(placeholder: THREE.Texture): PaperUniforms {
  return {
    uSwMode: { value: 0 },
    uSwHalf: { value: 1 },
    uSwP0: { value: new THREE.Vector2() },
    uSwDir: { value: new THREE.Vector2(0, -1) },
    uSwLen: { value: 1 },
    uSwJag: { value: new THREE.Vector4() },
    uSwFreq: { value: new THREE.Vector4(1, 2, 3, 0) },
    uSwPhase: { value: new THREE.Vector3() },
    uSwTip: { value: -1 },
    uSwBurn: { value: -2 },
    uSwHalfSize: { value: new THREE.Vector2(1, 1) },
    uSwCorner: { value: 0.12 },
    uSwFade: { value: 0 },
    uSwFaceRect: { value: new THREE.Vector4(-1, -1, 2, 2) },
    uSwBorder: { value: new THREE.Color(0xffffff) },
    uSwFaceTint: { value: new THREE.Color(0xffffff) },
    uSwBackTint: { value: new THREE.Color(0xffffff) },
    uSwCore: { value: new THREE.Color(PAPER_CORE_HEX) },
    uSwBackMap: { value: placeholder },
    uSwTime: { value: 0 },
  };
}

function createPaperMaterial(uniforms: PaperUniforms, map: THREE.Texture): THREE.MeshStandardMaterial {
  const material = new THREE.MeshStandardMaterial({
    color: 0xffffff,
    map,
    roughness: 0.64,
    metalness: 0,
    envMapIntensity: 0.2,
    side: THREE.DoubleSide,
    transparent: true,
  });
  material.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, uniforms);
    shader.vertexShader = PAPER_VERTEX + shader.vertexShader.replace("#include <begin_vertex>", PAPER_VERTEX_MAIN);
    shader.fragmentShader = shader.fragmentShader
      .replace("#include <common>", `#include <common>\n${PAPER_COMMON}\n${PAPER_FRAGMENT_PARS}`)
      .replace("#include <map_fragment>", PAPER_MAP)
      .replace("#include <roughnessmap_fragment>", PAPER_ROUGHNESS)
      .replace("#include <emissivemap_fragment>", PAPER_EMISSIVE);
  };
  // One program for every sheet: uniforms differ, the shader never relinks.
  material.customProgramCacheKey = () => "spellwake-departure-paper-1";
  return material;
}

function createPaperDepthMaterial(uniforms: PaperUniforms): THREE.MeshDepthMaterial {
  const material = new THREE.MeshDepthMaterial();
  material.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, uniforms);
    shader.vertexShader = PAPER_VERTEX + shader.vertexShader.replace("#include <begin_vertex>", PAPER_VERTEX_MAIN);
    shader.fragmentShader = shader.fragmentShader
      .replace("#include <common>", `#include <common>\n${PAPER_COMMON}`)
      .replace("void main() {", PAPER_DEPTH_MAIN);
  };
  material.customProgramCacheKey = () => "spellwake-departure-paper-depth-1";
  return material;
}

const BILLBOARD_VERTEX = /* glsl */ `
attribute vec3 iPos;
attribute vec2 iSize;
attribute float iLife;
attribute float iSeed;
uniform float uAnchor;
uniform float uUpright;
varying vec2 vUv;
varying float vLife;
varying float vSeed;
void main() {
  vUv = vec2(position.x + 0.5, position.y);
  vLife = iLife;
  vSeed = iSeed;
  vec3 right = normalize(vec3(viewMatrix[0][0], viewMatrix[1][0], viewMatrix[2][0]));
  vec3 camUp = normalize(vec3(viewMatrix[0][1], viewMatrix[1][1], viewMatrix[2][1]));
  vec3 up = normalize(mix(camUp, vec3(0.0, 1.0, 0.0), uUpright));
  vec2 corner = vec2(position.x, position.y - uAnchor);
  vec3 world = iPos + right * corner.x * iSize.x + up * corner.y * iSize.y;
  gl_Position = projectionMatrix * viewMatrix * vec4(world, 1.0);
}
`;

const BILLBOARD_NOISE = /* glsl */ `
uniform float uTime;
varying vec2 vUv;
varying float vLife;
varying float vSeed;
float bbHash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453123); }
float bbNoise(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(bbHash(i), bbHash(i + vec2(1.0, 0.0)), u.x),
             mix(bbHash(i + vec2(0.0, 1.0)), bbHash(i + vec2(1.0, 1.0)), u.x), u.y);
}
float bbFbm(vec2 p) {
  return 0.55 * bbNoise(p) + 0.3 * bbNoise(p * 2.13 + 7.1) + 0.15 * bbNoise(p * 4.37 + 3.3);
}
`;

// Procedural fire: an fbm-eroded flame column (wide hot base, licking body,
// detached wisps at the top) so overlapping sprites read as real, ragged
// paper fire along the burn line. Deep red fringe, orange body, amber heart.
const FLAME_FRAGMENT = /* glsl */ `
${BILLBOARD_NOISE}
void main() {
  vec2 uv = vUv;
  float t = uTime * 3.4 + vSeed * 17.0;
  vec2 q = vec2(uv.x - 0.5, uv.y * 1.05 - 0.18);
  float n = bbFbm(vec2(q.x * 2.6 + vSeed * 9.0, q.y * 2.4 - t)) * 0.72
          + bbFbm(vec2(q.x * 5.8 - vSeed, q.y * 5.4 - t * 1.8)) * 0.28;
  float d = length(q * vec2(1.25 + q.y * 1.15, 0.82)) - n * max(0.0, q.y + 0.28);
  float c = 1.0 - 7.5 * pow(max(0.0, d), 1.35);
  float c1 = clamp(n * clamp(c, 0.0, 1.0) * (1.55 - pow(1.05 * uv.y, 3.6)), 0.0, 1.0);
  float life = smoothstep(0.0, 0.18, vLife) * (1.0 - smoothstep(0.42, 1.0, vLife));
  float a = smoothstep(0.0, 0.85, clamp(c, 0.0, 1.0)) * (1.0 - smoothstep(0.66, 1.0, uv.y)) * smoothstep(0.0, 0.08, uv.y) * life;
  if (a < 0.004) discard;
  vec3 col = vec3(1.35 * c1, 0.92 * pow(c1, 2.2), 0.65 * pow(c1, 5.2));
  gl_FragColor = vec4(col * a * 0.52, 1.0);
  #include <tonemapping_fragment>
  #include <colorspace_fragment>
}
`;

// Dark grey curling smoke wisp, thinning as it rises and spreads.
const SMOKE_FRAGMENT = /* glsl */ `
${BILLBOARD_NOISE}
void main() {
  vec2 p = vUv - vec2(0.5);
  float t = uTime * 0.7 + vSeed * 9.0;
  float n = bbFbm(p * vec2(2.6, 1.8) + vec2(vSeed * 4.0, -t));
  float m = bbFbm(p * 5.0 + vec2(-t * 0.6, vSeed));
  p.x += (n - 0.5) * 0.35;
  float r = length(p * vec2(1.25, 0.85)) + (m - 0.5) * 0.3;
  float puff = 1.0 - smoothstep(0.08, 0.48, r);
  float life = smoothstep(0.0, 0.22, vLife) * (1.0 - smoothstep(0.3, 1.0, vLife));
  float a = puff * life * 0.32 * smoothstep(0.25, 0.7, n + 0.2);
  if (a < 0.003) discard;
  vec3 col = mix(vec3(0.06, 0.055, 0.05), vec3(0.19, 0.18, 0.17), m);
  gl_FragColor = vec4(col, a);
  #include <tonemapping_fragment>
  #include <colorspace_fragment>
}
`;

// Tiny drifting ember flake: hot core that cools from gold to deep red.
const EMBER_FRAGMENT = /* glsl */ `
${BILLBOARD_NOISE}
void main() {
  vec2 p = vUv - vec2(0.5);
  float d = length(p);
  float disc = 1.0 - smoothstep(0.08, 0.5, d);
  float flicker = 0.55 + 0.45 * bbNoise(vec2(uTime * 14.0 + vSeed * 31.0, vSeed));
  float life = smoothstep(0.0, 0.08, vLife) * (1.0 - smoothstep(0.5, 1.0, vLife));
  float a = disc * flicker * life;
  if (a < 0.003) discard;
  vec3 col = mix(vec3(1.0, 0.78, 0.4), vec3(0.95, 0.22, 0.04), smoothstep(0.1, 0.8, vLife));
  gl_FragColor = vec4(col * a * 2.2, 1.0);
  #include <tonemapping_fragment>
  #include <colorspace_fragment>
}
`;

type BillboardOptions = {
  capacity: number;
  fragmentShader: string;
  blending: THREE.Blending;
  anchor: number;
  upright: number;
  renderOrder: number;
  drag: number;
  buoyancy: number;
  sway: number;
  /** Size multiplier reached at the end of life. */
  grow: number;
};

/** One instanced draw call of camera-facing soft particles. */
class BillboardParticles {
  readonly mesh: THREE.Mesh;
  readonly material: THREE.ShaderMaterial;
  private readonly geometry: THREE.InstancedBufferGeometry;
  private readonly iPos: THREE.InstancedBufferAttribute;
  private readonly iSize: THREE.InstancedBufferAttribute;
  private readonly iLife: THREE.InstancedBufferAttribute;
  private readonly iSeed: THREE.InstancedBufferAttribute;
  private readonly vel: Float32Array;
  private readonly age: Float32Array;
  private readonly life: Float32Array;
  private readonly size0: Float32Array;
  private readonly opts: BillboardOptions;
  count = 0;

  constructor(opts: BillboardOptions) {
    this.opts = opts;
    const cap = opts.capacity;
    const geometry = new THREE.InstancedBufferGeometry();
    geometry.setAttribute(
      "position",
      new THREE.BufferAttribute(new Float32Array([-0.5, 0, 0, 0.5, 0, 0, 0.5, 1, 0, -0.5, 1, 0]), 3),
    );
    geometry.setIndex([0, 1, 2, 0, 2, 3]);
    const attr = (size: number) => {
      const a = new THREE.InstancedBufferAttribute(new Float32Array(cap * size), size);
      a.setUsage(THREE.DynamicDrawUsage);
      return a;
    };
    this.iPos = attr(3);
    this.iSize = attr(2);
    this.iLife = attr(1);
    this.iSeed = attr(1);
    geometry.setAttribute("iPos", this.iPos);
    geometry.setAttribute("iSize", this.iSize);
    geometry.setAttribute("iLife", this.iLife);
    geometry.setAttribute("iSeed", this.iSeed);
    geometry.instanceCount = 0;
    this.geometry = geometry;
    this.material = new THREE.ShaderMaterial({
      vertexShader: BILLBOARD_VERTEX,
      fragmentShader: opts.fragmentShader,
      uniforms: {
        uTime: { value: 0 },
        uAnchor: { value: opts.anchor },
        uUpright: { value: opts.upright },
      },
      transparent: true,
      depthWrite: false,
      blending: opts.blending,
    });
    this.mesh = new THREE.Mesh(geometry, this.material);
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = opts.renderOrder;
    this.mesh.visible = false;
    this.vel = new Float32Array(cap * 3);
    this.age = new Float32Array(cap);
    this.life = new Float32Array(cap);
    this.size0 = new Float32Array(cap * 2);
  }

  spawn(
    x: number, y: number, z: number,
    vx: number, vy: number, vz: number,
    width: number, height: number,
    life: number, seed: number,
  ): void {
    if (this.count >= this.opts.capacity) return;
    const i = this.count++;
    this.iPos.setXYZ(i, x, y, z);
    this.vel[i * 3] = vx;
    this.vel[i * 3 + 1] = vy;
    this.vel[i * 3 + 2] = vz;
    this.size0[i * 2] = width;
    this.size0[i * 2 + 1] = height;
    this.iSize.setXY(i, width, height);
    this.age[i] = 0;
    this.life[i] = Math.max(0.05, life);
    this.iLife.setX(i, 0);
    this.iSeed.setX(i, seed);
  }

  step(dt: number, time: number): void {
    this.material.uniforms.uTime!.value = time;
    const { drag, buoyancy, sway, grow } = this.opts;
    const damp = Math.exp(-drag * dt);
    const pos = this.iPos.array as Float32Array;
    const size = this.iSize.array as Float32Array;
    const lifeArr = this.iLife.array as Float32Array;
    const seeds = this.iSeed.array as Float32Array;
    for (let i = this.count - 1; i >= 0; i--) {
      this.age[i]! += dt;
      if (this.age[i]! >= this.life[i]!) {
        this.remove(i);
        continue;
      }
      const seed = seeds[i]!;
      const v = i * 3;
      this.vel[v] = (this.vel[v]! + sway * Math.sin(time * 3.1 + seed * 17.3) * dt) * damp;
      this.vel[v + 1] = (this.vel[v + 1]! + buoyancy * dt) * damp;
      this.vel[v + 2] = (this.vel[v + 2]! + sway * Math.cos(time * 2.7 + seed * 11.1) * dt) * damp;
      pos[v] = pos[v]! + this.vel[v]! * dt;
      pos[v + 1] = pos[v + 1]! + this.vel[v + 1]! * dt;
      pos[v + 2] = pos[v + 2]! + this.vel[v + 2]! * dt;
      const u = this.age[i]! / this.life[i]!;
      lifeArr[i] = u;
      const g = 1 + (grow - 1) * u;
      size[i * 2] = this.size0[i * 2]! * g;
      size[i * 2 + 1] = this.size0[i * 2 + 1]! * g;
    }
    this.geometry.instanceCount = this.count;
    this.mesh.visible = this.count > 0;
    this.iPos.needsUpdate = true;
    this.iSize.needsUpdate = true;
    this.iLife.needsUpdate = true;
    this.iSeed.needsUpdate = true;
  }

  private remove(i: number): void {
    const last = --this.count;
    if (i === last) return;
    const copy = (arr: Float32Array, n: number) => {
      for (let k = 0; k < n; k++) arr[i * n + k] = arr[last * n + k]!;
    };
    copy(this.iPos.array as Float32Array, 3);
    copy(this.iSize.array as Float32Array, 2);
    copy(this.iLife.array as Float32Array, 1);
    copy(this.iSeed.array as Float32Array, 1);
    copy(this.vel, 3);
    copy(this.size0, 2);
    this.age[i] = this.age[last]!;
    this.life[i] = this.life[last]!;
  }

  clear(): void {
    this.count = 0;
    this.geometry.instanceCount = 0;
    this.mesh.visible = false;
  }

  dispose(): void {
    this.geometry.dispose();
    this.material.dispose();
  }
}

/** Torn-paper scrap outline (irregular, never a clean square). */
function createScrapGeometry(): THREE.BufferGeometry {
  const shape = new THREE.Shape();
  const pts: Array<[number, number]> = [
    [-0.5, -0.38], [-0.12, -0.5], [0.42, -0.44], [0.5, 0.08], [0.3, 0.5], [-0.2, 0.42], [-0.46, 0.12],
  ];
  shape.moveTo(pts[0]![0], pts[0]![1]);
  for (const [x, y] of pts.slice(1)) shape.lineTo(x, y);
  shape.closePath();
  return new THREE.ShapeGeometry(shape);
}

/** Lit, spinning paper scraps and fibres that flutter down onto the mat. */
class ShredField {
  readonly mesh: THREE.InstancedMesh;
  private readonly geometry: THREE.BufferGeometry;
  private readonly material: THREE.MeshStandardMaterial;
  private readonly pos: Float32Array;
  private readonly vel: Float32Array;
  private readonly quat: Float32Array;
  private readonly spin: Float32Array;
  private readonly size: Float32Array;
  private readonly age: Float32Array;
  private readonly life: Float32Array;
  private readonly colors: THREE.Color[];
  private readonly floorY: Float32Array;
  private readonly matrix = new THREE.Matrix4();
  private readonly q = new THREE.Quaternion();
  private readonly dq = new THREE.Quaternion();
  private readonly axis = new THREE.Vector3();
  private readonly p = new THREE.Vector3();
  private readonly s = new THREE.Vector3();
  count = 0;

  constructor() {
    this.geometry = createScrapGeometry();
    this.material = new THREE.MeshStandardMaterial({
      color: 0xffffff,
      roughness: 0.86,
      metalness: 0,
      envMapIntensity: 0.18,
      side: THREE.DoubleSide,
    });
    this.mesh = new THREE.InstancedMesh(this.geometry, this.material, MAX_SHREDS);
    this.mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    // Allocate per-instance colour up front so the program never changes.
    this.mesh.setColorAt(0, new THREE.Color(PAPER_CORE_HEX));
    this.mesh.count = 0;
    this.mesh.frustumCulled = false;
    this.mesh.visible = false;
    this.pos = new Float32Array(MAX_SHREDS * 3);
    this.vel = new Float32Array(MAX_SHREDS * 3);
    this.quat = new Float32Array(MAX_SHREDS * 4);
    this.spin = new Float32Array(MAX_SHREDS * 3);
    this.size = new Float32Array(MAX_SHREDS * 2);
    this.age = new Float32Array(MAX_SHREDS);
    this.life = new Float32Array(MAX_SHREDS);
    this.floorY = new Float32Array(MAX_SHREDS);
    this.colors = Array.from({ length: MAX_SHREDS }, () => new THREE.Color());
  }

  spawn(
    at: THREE.Vector3,
    vel: THREE.Vector3,
    spin: THREE.Vector3,
    width: number,
    height: number,
    life: number,
    color: THREE.Color,
    floor: number,
    orientation: THREE.Quaternion,
  ): void {
    if (this.count >= MAX_SHREDS) return;
    const i = this.count++;
    this.pos.set([at.x, at.y, at.z], i * 3);
    this.vel.set([vel.x, vel.y, vel.z], i * 3);
    this.spin.set([spin.x, spin.y, spin.z], i * 3);
    this.quat.set([orientation.x, orientation.y, orientation.z, orientation.w], i * 4);
    this.size.set([width, height], i * 2);
    this.age[i] = 0;
    this.life[i] = life;
    this.floorY[i] = floor;
    this.colors[i]!.copy(color);
  }

  step(dt: number): void {
    const gravity = 7.5;
    const damp = Math.exp(-2.6 * dt);
    for (let i = this.count - 1; i >= 0; i--) {
      this.age[i]! += dt;
      if (this.age[i]! >= this.life[i]!) {
        this.remove(i);
        continue;
      }
      const v = i * 3;
      const landed = this.pos[v + 1]! <= this.floorY[i]!;
      if (!landed) {
        // Paper flutters: drag dominates, with a sideways sway as it falls.
        const t = this.age[i]!;
        this.vel[v] = (this.vel[v]! + Math.sin(t * 9 + i) * 1.4 * dt) * damp;
        this.vel[v + 1] = (this.vel[v + 1]! - gravity * dt) * damp;
        this.vel[v + 2] = (this.vel[v + 2]! + Math.cos(t * 7 + i * 1.7) * 1.4 * dt) * damp;
        this.pos[v] = this.pos[v]! + this.vel[v]! * dt;
        this.pos[v + 1] = Math.max(this.floorY[i]!, this.pos[v + 1]! + this.vel[v + 1]! * dt);
        this.pos[v + 2] = this.pos[v + 2]! + this.vel[v + 2]! * dt;
        this.q.fromArray(this.quat, i * 4);
        this.axis.fromArray(this.spin, v);
        const rate = this.axis.length();
        if (rate > 1e-4) {
          this.dq.setFromAxisAngle(this.axis.multiplyScalar(1 / rate), rate * dt);
          this.q.premultiply(this.dq);
          this.q.toArray(this.quat, i * 4);
        }
      } else {
        // Settle flat on the mat.
        this.q.fromArray(this.quat, i * 4);
        this.dq.setFromAxisAngle(this.axis.set(1, 0, 0), -Math.PI / 2);
        this.q.slerp(this.dq, 1 - Math.exp(-12 * dt));
        this.q.toArray(this.quat, i * 4);
      }
    }
    for (let i = 0; i < this.count; i++) {
      const u = this.age[i]! / this.life[i]!;
      const shrink = 1 - THREE.MathUtils.smoothstep(u, 0.72, 1);
      this.p.fromArray(this.pos, i * 3);
      this.q.fromArray(this.quat, i * 4);
      this.s.set(this.size[i * 2]! * shrink, this.size[i * 2 + 1]! * shrink, 1);
      this.matrix.compose(this.p, this.q, this.s);
      this.mesh.setMatrixAt(i, this.matrix);
      this.mesh.setColorAt(i, this.colors[i]!);
    }
    this.mesh.count = this.count;
    this.mesh.visible = this.count > 0;
    this.mesh.instanceMatrix.needsUpdate = true;
    if (this.mesh.instanceColor) this.mesh.instanceColor.needsUpdate = true;
  }

  private remove(i: number): void {
    const last = --this.count;
    if (i === last) return;
    const copy = (arr: Float32Array, n: number) => {
      for (let k = 0; k < n; k++) arr[i * n + k] = arr[last * n + k]!;
    };
    copy(this.pos, 3);
    copy(this.vel, 3);
    copy(this.quat, 4);
    copy(this.spin, 3);
    copy(this.size, 2);
    this.age[i] = this.age[last]!;
    this.life[i] = this.life[last]!;
    this.floorY[i] = this.floorY[last]!;
    this.colors[i]!.copy(this.colors[last]!);
  }

  clear(): void {
    this.count = 0;
    this.mesh.count = 0;
    this.mesh.visible = false;
  }

  dispose(): void {
    this.geometry.dispose();
    this.material.dispose();
    this.mesh.dispose();
  }
}

// ---------------------------------------------------------------------------
// Departures

type Sheet = {
  mesh: THREE.Mesh;
  geometry: THREE.BufferGeometry;
  material: THREE.MeshStandardMaterial;
  depth: THREE.MeshDepthMaterial;
  uniforms: PaperUniforms;
};

type Tear = {
  p0x: number; p0y: number;
  tx: number; ty: number;
  nx: number; ny: number;
  len: number;
  amp: [number, number, number];
  freq: [number, number, number];
  phase: [number, number, number];
};

type RipHalf = Sheet & { sign: 1 | -1; pivotX: number; pivotY: number; twist: number; yaw: number; phase: number };

type RipDeparture = {
  kind: "rip";
  startAt: number;
  speed: number;
  group: THREE.Group;
  base: THREE.Vector3;
  scale: number;
  zSign: number;
  halfW: number;
  halfH: number;
  rest: Float32Array;
  s: Float32Array;
  d: Float32Array;
  tear: Tear;
  halves: [RipHalf, RipHalf];
  border: THREE.Color;
  back: THREE.Color;
  rand: () => number;
  fibreClock: number;
  burst: boolean;
  density: number;
};

type BurnDeparture = {
  kind: "burn";
  startAt: number;
  speed: number;
  group: THREE.Group;
  base: THREE.Vector3;
  scale: number;
  zSign: number;
  rest: Float32Array;
  field: Float32Array;
  dirX: number;
  dirY: number;
  sheet: Sheet;
  rand: () => number;
  flameAcc: number;
  smokeAcc: number;
  emberAcc: number;
  candidates: Int32Array;
  center: THREE.Vector3;
  prevCenter: THREE.Vector3;
  frontVel: THREE.Vector3;
  activity: number;
  density: number;
  gone: boolean;
};

type GlideDeparture = {
  kind: "hand" | "library";
  startAt: number;
  speed: number;
  glide: DepartureGlide;
  control: THREE.Vector3;
  faceUp: THREE.Quaternion;
  done: boolean;
};

type Departure = RipDeparture | BurnDeparture | GlideDeparture;

function seededRandom(seed: number): () => number {
  let state = (seed >>> 0) || 0x9e3779b9;
  return () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state / 4294967296;
  };
}

function clamp01(x: number): number {
  return x < 0 ? 0 : x > 1 ? 1 : x;
}

function smooth(e0: number, e1: number, x: number): number {
  const t = clamp01((x - e0) / (e1 - e0));
  return t * t * (3 - 2 * t);
}

function easeOutCubic(x: number): number {
  const t = 1 - clamp01(x);
  return 1 - t * t * t;
}

function smoother(x: number): number {
  const t = clamp01(x);
  return t * t * t * (t * (6 * t - 15) + 10);
}

function hash2(x: number, y: number): number {
  const s = Math.sin(x * 127.1 + y * 311.7) * 43758.5453123;
  return s - Math.floor(s);
}

function noise2(x: number, y: number): number {
  const ix = Math.floor(x);
  const iy = Math.floor(y);
  const fx = x - ix;
  const fy = y - iy;
  const ux = fx * fx * (3 - 2 * fx);
  const uy = fy * fy * (3 - 2 * fy);
  const a = hash2(ix, iy);
  const b = hash2(ix + 1, iy);
  const c = hash2(ix, iy + 1);
  const d = hash2(ix + 1, iy + 1);
  return (a + (b - a) * ux) * (1 - uy) + (c + (d - c) * ux) * uy;
}

function tearJag(tear: Tear, s: number): number {
  const k = Math.PI * 2;
  return (
    tear.amp[0] * Math.sin(k * tear.freq[0] * s + tear.phase[0]) +
    tear.amp[1] * Math.sin(k * tear.freq[1] * s + tear.phase[1]) +
    tear.amp[2] * Math.sin(k * tear.freq[2] * s + tear.phase[2])
  );
}

/** How far the tear has run (0..1, overshooting past the far edge). */
function tearTip(t: number): number {
  if (t <= RIP_LIFT) return -0.06;
  const u = clamp01((t - RIP_LIFT) / RIP_TEAR);
  // A sharp first bite, then a steady run that eases out at the far edge.
  return -0.06 + 1.24 * (0.4 * u + 0.6 * u * u * (3 - 2 * u));
}

/** Burn front position in the normalised burn field. */
function burnFront(t: number): number {
  if (t <= BURN_IGNITE) return -0.06;
  const u = clamp01((t - BURN_IGNITE) / BURN_SWEEP);
  // Catches slowly, takes hold, then races across the dry stock.
  return -0.06 + 1.3 * (0.35 * u * u + 0.65 * u * u * (3 - 2 * u));
}

export class CardDepartures {
  readonly group = new THREE.Group();
  /** Warm fire lights stay mounted at zero intensity: a burn never relinks shaders. */
  readonly lights = new THREE.Group();
  private readonly fireLights: THREE.PointLight[] = [];
  private readonly flames: BillboardParticles;
  private readonly smoke: BillboardParticles;
  private readonly embers: BillboardParticles;
  private readonly shreds: ShredField;
  private readonly placeholder: THREE.DataTexture;
  private readonly template: Sheet;
  private readonly active: Departure[] = [];
  private readonly scratchV = new THREE.Vector3();
  private readonly scratchV2 = new THREE.Vector3();
  private readonly scratchQ = new THREE.Quaternion();
  private readonly scratchQ2 = new THREE.Quaternion();
  private readonly scratchM = new THREE.Matrix4();
  private readonly flipAxis = new THREE.Vector3(0, 1, 0);
  private readonly color = new THREE.Color();
  private time = 0;
  private fastMode = false;
  private floorY = 0.18;
  private disposed = false;

  constructor() {
    this.group.name = "spellwake-departures";
    this.lights.name = "spellwake-departure-lights";
    for (let i = 0; i < FIRE_LIGHT_COUNT; i++) {
      const light = new THREE.PointLight(FIRE_HEX, 0, 14, 2);
      light.castShadow = false;
      this.lights.add(light);
      this.fireLights.push(light);
    }
    this.placeholder = new THREE.DataTexture(new Uint8Array([255, 255, 255, 255]), 1, 1);
    this.placeholder.needsUpdate = true;
    this.flames = new BillboardParticles({
      capacity: MAX_FLAMES,
      fragmentShader: FLAME_FRAGMENT,
      blending: THREE.AdditiveBlending,
      anchor: 0.1,
      upright: 0.45,
      renderOrder: 22,
      drag: 0.25,
      buoyancy: 0.35,
      sway: 0.28,
      grow: 0.78,
    });
    this.smoke = new BillboardParticles({
      capacity: MAX_SMOKE,
      fragmentShader: SMOKE_FRAGMENT,
      blending: THREE.NormalBlending,
      anchor: 0.5,
      upright: 0,
      renderOrder: 21,
      drag: 0.9,
      buoyancy: 0.7,
      sway: 0.9,
      grow: 2.6,
    });
    this.embers = new BillboardParticles({
      capacity: MAX_EMBERS,
      fragmentShader: EMBER_FRAGMENT,
      blending: THREE.AdditiveBlending,
      anchor: 0.5,
      upright: 0,
      renderOrder: 23,
      drag: 1.4,
      buoyancy: 1.5,
      sway: 3.2,
      grow: 0.7,
    });
    this.shreds = new ShredField();
    this.group.add(this.smoke.mesh, this.flames.mesh, this.embers.mesh, this.shreds.mesh);
    // A hidden template sheet links the paper programs with the first frame.
    this.template = this.createSheet(this.placeholder, 2, 2, 1, 1);
    this.template.mesh.visible = false;
    this.group.add(this.template.mesh);
  }

  /** Spike Fast Mode plays every departure at 0.55x duration. */
  configure(options: { fastMode?: boolean | undefined; floorY?: number | undefined }): void {
    this.fastMode = Boolean(options.fastMode);
    if (options.floorY !== undefined) this.floorY = options.floorY;
  }

  get speed(): number {
    return this.fastMode ? 0.55 : 1;
  }

  get hasActive(): boolean {
    return (
      this.active.length > 0 ||
      this.flames.count > 0 ||
      this.smoke.count > 0 ||
      this.embers.count > 0 ||
      this.shreds.count > 0 ||
      this.fireLights.some((light) => light.intensity > 0)
    );
  }

  /** Number of cards currently departing. */
  get activeCount(): number {
    return this.active.length;
  }

  /** Begin a departure at `now` (ms, frame clock). */
  start(request: DepartureRequest, now: number, density = 1): void {
    if (this.disposed) return;
    const speed = this.speed;
    const startAt = now + Math.max(0, request.delay) * 1000;
    if (request.kind === "hand" || request.kind === "library") {
      const { glide } = request;
      const from = glide.from.position;
      const to = glide.to.position;
      const control = from.clone().lerp(to, request.kind === "library" ? 0.5 : 0.32);
      control.y = Math.max(from.y, to.y) + glide.arc;
      const faceUp = glide.to.quaternion.clone();
      if (glide.flip) faceUp.multiply(this.scratchQ.setFromAxisAngle(this.flipAxis, -Math.PI));
      glide.group.position.copy(glide.from.position);
      glide.group.quaternion.copy(glide.from.quaternion);
      this.active.push({ kind: request.kind, startAt, speed, glide, control, faceUp, done: false });
    } else if (request.kind === "rip") {
      this.active.push(this.createRip(request.sheet, startAt, speed, request.seed, density));
    } else {
      this.active.push(this.createBurn(request.sheet, startAt, speed, request.seed, density));
    }
  }

  step(now: number, dt: number): void {
    if (this.disposed) return;
    this.time += dt;
    for (let i = this.active.length - 1; i >= 0; i--) {
      const fx = this.active[i]!;
      const t = (now - fx.startAt) / 1000 / fx.speed;
      let finished: boolean;
      if (fx.kind === "rip") finished = this.stepRip(fx, t, dt);
      else if (fx.kind === "burn") finished = this.stepBurn(fx, t, dt);
      else finished = this.stepGlide(fx, t);
      if (finished) {
        this.active.splice(i, 1);
        this.retire(fx);
      }
    }
    this.flames.step(dt, this.time);
    this.smoke.step(dt, this.time);
    this.embers.step(dt, this.time);
    this.shreds.step(dt);
    this.updateFireLights();
  }

  /** Finish every departure immediately (reduced motion, teardown). */
  clear(): void {
    for (const fx of this.active.splice(0)) this.retire(fx);
    this.flames.clear();
    this.smoke.clear();
    this.embers.clear();
    this.shreds.clear();
    for (const light of this.fireLights) light.intensity = 0;
  }

  dispose(): void {
    if (this.disposed) return;
    this.clear();
    this.disposed = true;
    this.disposeSheet(this.template);
    this.flames.dispose();
    this.smoke.dispose();
    this.embers.dispose();
    this.shreds.dispose();
    this.placeholder.dispose();
    this.group.removeFromParent();
    this.lights.removeFromParent();
  }

  // -- construction -----------------------------------------------------------

  private createSheet(
    faceMap: THREE.Texture,
    width: number,
    height: number,
    segX = SHEET_SEG_X,
    segY = SHEET_SEG_Y,
  ): Sheet {
    const geometry = new THREE.PlaneGeometry(width, height, segX, segY);
    (geometry.getAttribute("position") as THREE.BufferAttribute).setUsage(THREE.DynamicDrawUsage);
    (geometry.getAttribute("normal") as THREE.BufferAttribute).setUsage(THREE.DynamicDrawUsage);
    geometry.setAttribute(
      "aBurn",
      new THREE.BufferAttribute(new Float32Array(geometry.getAttribute("position").count), 1),
    );
    const uniforms = paperUniforms(this.placeholder);
    uniforms.uSwHalfSize.value.set(width / 2, height / 2);
    const material = createPaperMaterial(uniforms, faceMap);
    const depth = createPaperDepthMaterial(uniforms);
    const mesh = new THREE.Mesh(geometry, material);
    mesh.customDepthMaterial = depth;
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    mesh.frustumCulled = false;
    return { mesh, geometry, material, depth, uniforms };
  }

  private dressSheet(sheet: Sheet, source: DepartureSheet): void {
    const u = sheet.uniforms;
    u.uSwCorner.value = source.corner;
    u.uSwFaceRect.value.set(-source.faceWidth / 2, -source.faceHeight / 2, source.faceWidth, source.faceHeight);
    u.uSwBorder.value.copy(source.border);
    u.uSwFaceTint.value.copy(source.faceTint);
    u.uSwBackTint.value.copy(source.backTint);
    u.uSwBackMap.value = source.backMap ?? this.placeholder;
  }

  private placeGroup(source: DepartureSheet): THREE.Group {
    const group = new THREE.Group();
    group.position.copy(source.position);
    group.quaternion.copy(source.quaternion);
    group.scale.setScalar(source.scale);
    this.group.add(group);
    return group;
  }

  private localUpSign(quaternion: THREE.Quaternion): number {
    // Card local +z is its face normal; face-down cards point it at the mat.
    this.scratchV.set(0, 0, 1).applyQuaternion(quaternion);
    return this.scratchV.y >= 0 ? 1 : -1;
  }

  private createRip(source: DepartureSheet, startAt: number, speed: number, seed: number, density: number): RipDeparture {
    const rand = seededRandom(seed);
    const halfW = source.width / 2;
    const halfH = source.height / 2;
    // A diagonal seam from one long edge to the other, entering just off the card.
    const fromTop = rand() < 0.5;
    const x0 = (rand() - 0.5) * source.width * 0.26;
    const lean = (rand() < 0.5 ? -1 : 1) * source.width * (0.16 + rand() * 0.14);
    const x1 = THREE.MathUtils.clamp(x0 + lean, -halfW * 0.62, halfW * 0.62);
    const yA = halfH + 0.06;
    const startX = fromTop ? x0 : x1;
    const startY = fromTop ? yA : -yA;
    const endX = fromTop ? x1 : x0;
    const endY = fromTop ? -yA : yA;
    const len = Math.hypot(endX - startX, endY - startY);
    const tx = (endX - startX) / len;
    const ty = (endY - startY) / len;
    const tear: Tear = {
      p0x: startX, p0y: startY, tx, ty, nx: -ty, ny: tx, len,
      amp: [0.07 + rand() * 0.05, 0.03 + rand() * 0.02, 0.012 + rand() * 0.008],
      freq: [1.2 + rand() * 0.8, 3.5 + rand() * 1.5, 9 + rand() * 4],
      phase: [rand() * 6.283, rand() * 6.283, rand() * 6.283],
    };
    const fineSeed = rand() * 100;
    const group = this.placeGroup(source);
    const halves = ([1, -1] as const).map((sign) => {
      const sheet = this.createSheet(source.faceMap ?? this.placeholder, source.width, source.height);
      this.dressSheet(sheet, source);
      const u = sheet.uniforms;
      u.uSwMode.value = 1;
      u.uSwHalf.value = sign;
      u.uSwP0.value.set(tear.p0x, tear.p0y);
      u.uSwDir.value.set(tear.tx, tear.ty);
      u.uSwLen.value = tear.len;
      u.uSwJag.value.set(tear.amp[0], tear.amp[1], tear.amp[2], 0.018);
      u.uSwFreq.value.set(tear.freq[0], tear.freq[1], tear.freq[2], fineSeed);
      u.uSwPhase.value.set(tear.phase[0], tear.phase[1], tear.phase[2]);
      u.uSwTip.value = -0.06;
      group.add(sheet.mesh);
      return {
        ...sheet,
        sign,
        pivotX: 0,
        pivotY: 0,
        twist: (0.48 + rand() * 0.24) * (sign > 0 ? 1 : 0.8),
        yaw: 0.2 + rand() * 0.16,
        phase: rand() * 6.283,
      } satisfies RipHalf;
    }) as [RipHalf, RipHalf];
    const pos = halves[0].geometry.getAttribute("position") as THREE.BufferAttribute;
    const rest = Float32Array.from(pos.array as Float32Array);
    const n = pos.count;
    const s = new Float32Array(n);
    const d = new Float32Array(n);
    let ax = 0, ay = 0, an = 0, bx = 0, by = 0, bn = 0;
    for (let i = 0; i < n; i++) {
      const px = rest[i * 3]!;
      const py = rest[i * 3 + 1]!;
      const rx = px - tear.p0x;
      const ry = py - tear.p0y;
      const along = (rx * tear.tx + ry * tear.ty) / tear.len;
      const dist = rx * tear.nx + ry * tear.ny - tearJag(tear, along);
      s[i] = along;
      d[i] = dist;
      if (dist >= 0) {
        ax += px; ay += py; an++;
      } else {
        bx += px; by += py; bn++;
      }
    }
    halves[0].pivotX = ax / Math.max(1, an);
    halves[0].pivotY = ay / Math.max(1, an);
    halves[1].pivotX = bx / Math.max(1, bn);
    halves[1].pivotY = by / Math.max(1, bn);
    return {
      kind: "rip",
      startAt,
      speed,
      group,
      base: source.position.clone(),
      scale: source.scale,
      zSign: this.localUpSign(source.quaternion),
      halfW,
      halfH,
      rest,
      s,
      d,
      tear,
      halves,
      border: source.border.clone(),
      back: source.backTint.clone(),
      rand,
      fibreClock: 0,
      burst: false,
      density,
    };
  }

  private createBurn(source: DepartureSheet, startAt: number, speed: number, seed: number, density: number): BurnDeparture {
    const rand = seededRandom(seed);
    const sheet = this.createSheet(source.faceMap ?? this.placeholder, source.width, source.height);
    this.dressSheet(sheet, source);
    sheet.uniforms.uSwBurn.value = -0.06;
    const group = this.placeGroup(source);
    group.add(sheet.mesh);
    const pos = sheet.geometry.getAttribute("position") as THREE.BufferAttribute;
    const rest = Float32Array.from(pos.array as Float32Array);
    const n = pos.count;
    const halfW = source.width / 2;
    const halfH = source.height / 2;
    // Ignite at a lower corner and sweep diagonally with an organic, wavy front.
    const cx = (rand() < 0.5 ? -1 : 1) * halfW * 0.92;
    const cy = (rand() < 0.65 ? -1 : 1) * halfH * 0.92;
    const angle = Math.atan2(-cy, -cx) + (rand() - 0.5) * 0.5;
    const dirX = Math.cos(angle);
    const dirY = Math.sin(angle);
    const ox = rand() * 40;
    const oy = rand() * 40;
    const raw = new Float32Array(n);
    let lo = Infinity;
    let hi = -Infinity;
    for (let i = 0; i < n; i++) {
      const x = rest[i * 3]! - cx;
      const y = rest[i * 3 + 1]! - cy;
      const planar = x * dirX + y * dirY;
      const radial = Math.hypot(x, y);
      const warp =
        0.55 * (noise2(rest[i * 3]! * 0.9 + ox, rest[i * 3 + 1]! * 0.9 + oy) - 0.5) +
        0.25 * (noise2(rest[i * 3]! * 2.1 + oy, rest[i * 3 + 1]! * 2.1 + ox) - 0.5);
      raw[i] = 0.6 * planar + 0.4 * radial + warp * 0.9;
      lo = Math.min(lo, raw[i]!);
      hi = Math.max(hi, raw[i]!);
    }
    const field = new Float32Array(n);
    for (let i = 0; i < n; i++) field[i] = (raw[i]! - lo) / (hi - lo);
    const burnAttr = sheet.geometry.getAttribute("aBurn") as THREE.BufferAttribute;
    (burnAttr.array as Float32Array).set(field);
    burnAttr.needsUpdate = true;
    return {
      kind: "burn",
      startAt,
      speed,
      group,
      base: source.position.clone(),
      scale: source.scale,
      zSign: this.localUpSign(source.quaternion),
      rest,
      field,
      dirX,
      dirY,
      sheet,
      rand,
      flameAcc: 0,
      smokeAcc: 0,
      emberAcc: 0,
      candidates: new Int32Array(n),
      center: new THREE.Vector3(),
      prevCenter: new THREE.Vector3(Number.NaN, 0, 0),
      frontVel: new THREE.Vector3(),
      activity: 0,
      density,
      gone: false,
    };
  }

  // -- animation --------------------------------------------------------------

  private stepRip(fx: RipDeparture, t: number, dt: number): boolean {
    const duration = DEPARTURE_DURATION.rip;
    if (t >= duration) return true;
    if (t < 0) return false;
    const lift = 0.2 * easeOutCubic(t / RIP_LIFT);
    fx.group.position.copy(fx.base).addScaledVector(WORLD_UP, lift * fx.scale);
    const flex = smooth(0, RIP_LIFT + 0.05, t) * (1 - smooth(RIP_TEAR_END, RIP_TEAR_END + 0.3, t));
    const tip = tearTip(t);
    const sepT = Math.max(0, t - RIP_TEAR_END);
    const k = sepT / (duration - RIP_TEAR_END);
    const fade = smooth(RIP_FADE_START, duration, t);
    for (const half of fx.halves) {
      this.deformHalf(fx, half, flex, tip, k, sepT);
      half.uniforms.uSwTip.value = tip;
      half.uniforms.uSwFade.value = fade;
      half.material.opacity = 1 - fade;
    }
    fx.group.updateMatrixWorld(true);
    // Fibres spit from the running tear tip; scraps burst as it breaks through.
    if (tip > 0 && tip < 1) {
      fx.fibreClock += dt;
      while (fx.fibreClock > 0.03) {
        fx.fibreClock -= 0.03;
        if (fx.rand() < 0.75 * fx.density) this.spawnScrap(fx, tip, true);
      }
    }
    if (!fx.burst && t >= RIP_TEAR_END) {
      fx.burst = true;
      const count = Math.max(5, Math.round(13 * fx.density));
      for (let i = 0; i < count; i++) this.spawnScrap(fx, fx.rand(), false);
    }
    return false;
  }

  private deformHalf(fx: RipDeparture, half: RipHalf, flex: number, tip: number, k: number, sepT: number): void {
    const pos = half.geometry.getAttribute("position") as THREE.BufferAttribute;
    const arr = pos.array as Float32Array;
    const { rest, s: S, d: D, tear, halfW, halfH, zSign } = fx;
    const sign = half.sign;
    const ek = easeOutCubic(k * 1.6);
    const curl = smooth(0, 0.7, k);
    // Rigid peel: the fresh edge rises (twist about the seam), halves splay apart.
    const flutter = 0.12 * Math.sin(sepT * 10.5 + half.phase) * smooth(0, 0.3, k);
    const twist = -sign * (half.twist * ek + flutter) * zSign;
    const yaw = sign * (half.yaw * ek + 0.05 * Math.sin(sepT * 6.3 + half.phase * 1.3) * smooth(0, 0.4, k));
    this.scratchQ.setFromAxisAngle(this.scratchV.set(tear.tx, tear.ty, 0), twist);
    this.scratchQ2.setFromAxisAngle(this.scratchV2.set(0, 0, 1), yaw);
    this.scratchQ.premultiply(this.scratchQ2);
    const m = this.scratchM.makeRotationFromQuaternion(this.scratchQ).elements;
    const travel = sign * (0.62 * ek + 0.3 * k);
    const rise = zSign * (0.62 * (1 - Math.exp(-3.4 * k)) - 0.38 * k * k);
    const tX = tear.nx * travel;
    const tY = tear.ny * travel;
    const { pivotX, pivotY } = half;
    const peelSide = sign > 0 ? 0.34 : 0.15;
    for (let i = 0, n = pos.count; i < n; i++) {
      let x = rest[i * 3]!;
      let y = rest[i * 3 + 1]!;
      const s = S[i]!;
      const d = D[i]!;
      const ax = x / halfW;
      const ay = y / halfH;
      let z = flex * (0.09 * (1 - ax * ax) + 0.045 * ax * ay);
      const ad = Math.min(1, Math.abs(d) / halfW);
      const o = tip - s;
      if (o > 0) {
        // The halves part mostly out of plane: the torn white edges show,
        // not a wide slot of mat.
        const gap = sign * 0.075 * Math.pow(o, 1.2);
        x += tear.nx * gap;
        y += tear.ny * gap;
        z += peelSide * Math.pow(o, 1.5) * (0.55 + 0.45 * ad) + 0.05 * (1 - Math.exp(-o * 9)) * Math.exp(-Math.abs(d) / 0.28);
      }
      if (k > 0) {
        const along = 2 * s - 1;
        z += curl * (0.38 * ad * ad + 0.12 * along * along);
        const px = x - pivotX;
        const py = y - pivotY;
        const pz = z * zSign;
        x = pivotX + m[0]! * px + m[4]! * py + m[8]! * pz + tX;
        y = pivotY + m[1]! * px + m[5]! * py + m[9]! * pz + tY;
        z = m[2]! * px + m[6]! * py + m[10]! * pz + rise;
        arr[i * 3] = x;
        arr[i * 3 + 1] = y;
        arr[i * 3 + 2] = z;
        continue;
      }
      arr[i * 3] = x;
      arr[i * 3 + 1] = y;
      arr[i * 3 + 2] = z * zSign;
    }
    pos.needsUpdate = true;
    half.geometry.computeVertexNormals();
    half.geometry.computeBoundingSphere();
  }

  private spawnScrap(fx: RipDeparture, s: number, fibre: boolean): void {
    const { tear } = fx;
    const along = THREE.MathUtils.clamp(s, 0, 1);
    const jag = tearJag(tear, along);
    const lx = tear.p0x + tear.tx * tear.len * along + tear.nx * jag;
    const ly = tear.p0y + tear.ty * tear.len * along + tear.ny * jag;
    const at = fx.group.localToWorld(this.scratchV.set(lx, ly, 0.02 * fx.zSign));
    const side = fx.rand() < 0.5 ? -1 : 1;
    const nWorld = this.scratchV2.set(tear.nx, tear.ny, 0).transformDirection(fx.group.matrixWorld);
    const speed = fibre ? 0.4 + fx.rand() * 0.6 : 0.7 + fx.rand() * 1.4;
    const vel = new THREE.Vector3(
      nWorld.x * side * speed + (fx.rand() - 0.5) * 0.8,
      (fibre ? 0.7 : 1.3) + fx.rand() * (fibre ? 0.8 : 1.6),
      nWorld.z * side * speed + (fx.rand() - 0.5) * 0.8,
    );
    const spin = new THREE.Vector3(fx.rand() - 0.5, fx.rand() - 0.5, fx.rand() - 0.5).multiplyScalar(26);
    const base = (fibre ? 0.035 : 0.07 + fx.rand() * 0.09) * fx.scale;
    const aspect = fibre ? 3.5 + fx.rand() * 3 : 0.8 + fx.rand() * 1.6;
    const roll = fx.rand();
    this.color.setHex(PAPER_CORE_HEX);
    if (!fibre && roll > 0.55) this.color.copy(roll > 0.8 ? fx.back : fx.border).lerp(this.color, 0.25);
    const orientation = this.scratchQ2.setFromEuler(new THREE.Euler(fx.rand() * 6.28, fx.rand() * 6.28, fx.rand() * 6.28));
    this.shreds.spawn(at.clone(), vel, spin, base * aspect, base, 1.1 + fx.rand() * 0.6, this.color, this.floorY + 0.01, orientation);
  }

  private stepBurn(fx: BurnDeparture, t: number, dt: number): boolean {
    const duration = DEPARTURE_DURATION.burn;
    if (t >= duration) return true;
    fx.activity = 0;
    if (t < 0) return false;
    const front = burnFront(t);
    const remaining = 1 - smooth(0.88, 1.06, front);
    fx.activity =
      smooth(BURN_IGNITE - 0.02, BURN_IGNITE + 0.14, t) *
      (1 - smooth(BURN_END - 0.12, BURN_END + 0.14, t)) *
      remaining;
    fx.group.position.copy(fx.base).addScaledVector(WORLD_UP, 0.05 * fx.scale * smooth(0, 0.3, t));
    const sheet = fx.sheet;
    sheet.uniforms.uSwBurn.value = front;
    sheet.uniforms.uSwTime.value = this.time;
    if (!fx.gone && front > 1.08) {
      fx.gone = true;
      fx.activity = 0;
      sheet.mesh.visible = false;
    }
    let candidates = 0;
    if (!fx.gone) {
      const pos = sheet.geometry.getAttribute("position") as THREE.BufferAttribute;
      const arr = pos.array as Float32Array;
      const { rest, field, zSign } = fx;
      for (let i = 0, n = pos.count; i < n; i++) {
        const b = field[i]! - front;
        // Heat lifts and curls the stock just ahead of the flame; the burnt
        // edge keeps rolling over toward the fire.
        let lift: number;
        if (b > 0) {
          const w = Math.max(0, 1 - b / 0.24);
          lift = 0.3 * w * w;
        } else {
          lift = 0.3 + 1.2 * -b;
        }
        const x = rest[i * 3]! - fx.dirX * lift * 0.45;
        const y = rest[i * 3 + 1]! - fx.dirY * lift * 0.45;
        const ripple = 0.025 * Math.sin(rest[i * 3]! * 3.1 + rest[i * 3 + 1]! * 2.3 + t * 2) * fx.activity;
        arr[i * 3] = x;
        arr[i * 3 + 1] = y;
        arr[i * 3 + 2] = zSign * (lift + ripple);
        if (b > -0.07 && b < 0.035) fx.candidates[candidates++] = i;
      }
      pos.needsUpdate = true;
      sheet.geometry.computeVertexNormals();
      sheet.geometry.computeBoundingSphere();
      fx.group.updateMatrixWorld(true);
    }
    // Light follows the active front.
    if (candidates > 0) {
      const arr = (sheet.geometry.getAttribute("position") as THREE.BufferAttribute).array as Float32Array;
      fx.center.set(0, 0, 0);
      let used = 0;
      for (let c = 0; c < candidates; c += 3) {
        const i = fx.candidates[c]!;
        fx.center.add(this.scratchV.set(arr[i * 3]!, arr[i * 3 + 1]!, arr[i * 3 + 2]!));
        used++;
      }
      fx.center.multiplyScalar(1 / used);
      fx.group.localToWorld(fx.center);
      // Track the front so flames ride the edge as it races across.
      if (Number.isFinite(fx.prevCenter.x) && dt > 0) {
        fx.frontVel.subVectors(fx.center, fx.prevCenter).multiplyScalar(1 / dt);
        fx.frontVel.y = 0;
        if (fx.frontVel.length() > 6) fx.frontVel.setLength(6);
      }
      fx.prevCenter.copy(fx.center);
      this.emitFire(fx, candidates, dt);
    } else if (fx.gone) {
      fx.activity = 0;
    }
    return false;
  }

  private emitFire(fx: BurnDeparture, candidates: number, dt: number): void {
    const arr = (fx.sheet.geometry.getAttribute("position") as THREE.BufferAttribute).array as Float32Array;
    const front = fx.sheet.uniforms.uSwBurn.value;
    const rate = fx.activity * fx.density;
    const s = fx.scale;
    const pick = (lo: number, hi: number): THREE.Vector3 | null => {
      for (let tries = 0; tries < 6; tries++) {
        const i = fx.candidates[Math.floor(fx.rand() * candidates)]!;
        const b = fx.field[i]! - front;
        if (b < lo || b > hi) continue;
        return fx.group.localToWorld(this.scratchV.set(arr[i * 3]!, arr[i * 3 + 1]!, arr[i * 3 + 2]!));
      }
      return null;
    };
    const tail = 1 - smooth(0.86, 1.04, front);
    fx.flameAcc += dt * 165 * rate * tail;
    while (fx.flameAcc >= 1) {
      fx.flameAcc -= 1;
      // Born on the unburnt lip just ahead of the edge and carried with it,
      // so the fire hugs the curling cardstock rather than hanging in empty air.
      const p = pick(0, 0.045);
      if (!p) continue;
      const h = (0.38 + fx.rand() * 0.4) * s;
      this.flames.spawn(
        p.x, p.y, p.z,
        fx.frontVel.x + (fx.rand() - 0.5) * 0.06,
        0.18 + fx.rand() * 0.22,
        fx.frontVel.z + (fx.rand() - 0.5) * 0.06,
        h * (0.95 + fx.rand() * 0.35), h,
        0.16 + fx.rand() * 0.11, fx.rand(),
      );
    }
    fx.smokeAcc += dt * 14 * rate;
    while (fx.smokeAcc >= 1) {
      fx.smokeAcc -= 1;
      const p = pick(-0.07, -0.005);
      if (!p) continue;
      const size = (0.4 + fx.rand() * 0.3) * s;
      this.smoke.spawn(
        p.x, p.y + 0.3 * s, p.z,
        (fx.rand() - 0.5) * 0.25, 0.5 + fx.rand() * 0.45, (fx.rand() - 0.5) * 0.25,
        size * 0.8, size * 1.2,
        1.1 + fx.rand() * 0.7, fx.rand(),
      );
    }
    fx.emberAcc += dt * 34 * rate;
    while (fx.emberAcc >= 1) {
      fx.emberAcc -= 1;
      const p = pick(-0.03, 0.02);
      if (!p) continue;
      const size = (0.035 + fx.rand() * 0.04) * s;
      this.embers.spawn(
        p.x, p.y + 0.04, p.z,
        (fx.rand() - 0.5) * 0.9, 0.6 + fx.rand() * 1.3, (fx.rand() - 0.5) * 0.9,
        size, size,
        0.7 + fx.rand() * 0.9, fx.rand(),
      );
    }
  }

  private stepGlide(fx: GlideDeparture, t: number): boolean {
    const { glide } = fx;
    const duration = DEPARTURE_DURATION[fx.kind];
    if (t < 0) return false;
    const u = clamp01(t / duration);
    const group = glide.group;
    let scale: number;
    if (fx.kind === "hand") {
      const e = smoother(u);
      this.bezier(glide.from.position, fx.control, glide.to.position, e, group.position);
      // Lift off flat (untapping), then turn toward the hand as it glides in.
      this.scratchQ.slerpQuaternions(glide.from.quaternion, glide.untapped, smooth(0, 0.5, u));
      group.quaternion.slerpQuaternions(this.scratchQ, glide.to.quaternion, smooth(0.22, 1, u));
      scale = THREE.MathUtils.lerp(glide.from.scale, glide.to.scale, e);
    } else {
      if (u < LIBRARY_LAND) {
        const v = u / LIBRARY_LAND;
        const e = smoother(v);
        this.bezier(glide.from.position, fx.control, glide.to.position, e, group.position);
        this.scratchQ.slerpQuaternions(glide.from.quaternion, fx.faceUp, smooth(0, 0.85, v));
        const flip = glide.flip ? Math.PI * smooth(0.18, 0.78, v) : 0;
        group.quaternion.copy(this.scratchQ).multiply(this.scratchQ2.setFromAxisAngle(this.flipAxis, flip));
        scale = THREE.MathUtils.lerp(glide.from.scale, glide.to.scale, e);
      } else {
        // Land flush on the deck with a small damped settle.
        const w = (u - LIBRARY_LAND) / (1 - LIBRARY_LAND);
        group.position.copy(glide.to.position);
        group.position.y += 0.05 * glide.to.scale * Math.sin(Math.PI * w) * (1 - w) * (1 - w);
        group.quaternion.copy(glide.to.quaternion);
        scale = glide.to.scale;
      }
    }
    group.scale.set(scale, scale, scale * glide.thickness);
    return u >= 1;
  }

  private bezier(a: THREE.Vector3, c: THREE.Vector3, b: THREE.Vector3, t: number, out: THREE.Vector3): void {
    const mt = 1 - t;
    out.set(
      mt * mt * a.x + 2 * mt * t * c.x + t * t * b.x,
      mt * mt * a.y + 2 * mt * t * c.y + t * t * b.y,
      mt * mt * a.z + 2 * mt * t * c.z + t * t * b.z,
    );
  }

  private updateFireLights(): void {
    const burning = this.active.filter(
      (fx): fx is BurnDeparture => fx.kind === "burn" && fx.activity > 0.001,
    );
    const lights = this.fireLights;
    if (burning.length === 0) {
      for (const light of lights) light.intensity = 0;
      return;
    }
    // One shared pool of firelight per side of the board.
    burning.sort((a, b) => a.center.x - b.center.x);
    const groups = burning.length === 1 ? [burning] : [burning.slice(0, Math.ceil(burning.length / 2)), burning.slice(Math.ceil(burning.length / 2))];
    for (let g = 0; g < lights.length; g++) {
      const light = lights[g]!;
      const members = groups[g];
      if (!members || members.length === 0) {
        light.intensity = 0;
        continue;
      }
      let weight = 0;
      this.scratchV.set(0, 0, 0);
      for (const fx of members) {
        this.scratchV.addScaledVector(fx.center, fx.activity);
        weight += fx.activity;
      }
      this.scratchV.multiplyScalar(1 / Math.max(1e-4, weight));
      const scale = members[0]!.scale;
      light.position.set(this.scratchV.x, this.scratchV.y + 1.45 * scale, this.scratchV.z);
      const t = this.time;
      const flicker = 0.8 + 0.12 * Math.sin(t * 23 + g * 2.1) + 0.08 * Math.sin(t * 37.3 + g) + 0.1 * (noise2(t * 9, g * 3.7) - 0.5);
      light.intensity = 12.5 * Math.min(1.7, Math.sqrt(weight)) * flicker;
    }
  }

  private retire(fx: Departure): void {
    if (fx.kind === "rip") {
      for (const half of fx.halves) this.disposeSheet(half);
      fx.group.removeFromParent();
    } else if (fx.kind === "burn") {
      this.disposeSheet(fx.sheet);
      fx.group.removeFromParent();
    } else if (!fx.done) {
      fx.done = true;
      fx.glide.release();
    }
  }

  private disposeSheet(sheet: Sheet): void {
    sheet.mesh.removeFromParent();
    sheet.geometry.dispose();
    sheet.material.dispose();
    sheet.depth.dispose();
  }
}
