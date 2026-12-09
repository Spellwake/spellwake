/**
 * Single-shot WebGL2 backdrop upscaler implementing AMD FidelityFX Super
 * Resolution 1.0 (EASU edge-directed spatial upsampling + RCAS robust
 * contrast-adaptive sharpening) with subtle monochromatic print grain.
 *
 * The WebGL2 context is created on demand, rendered once into an offscreen
 * canvas, blitted directly to a lightweight 2D canvas (avoiding slow WebP/PNG
 * encoding and Safari's WebP fallback), and immediately released so it never
 * holds a persistent WebGL context alongside the app's 3D scenes.
 */

const MIN_UPSCALE_SOURCE_LONG_EDGE = 1600;
const MAX_TARGET_LONG_EDGE = 2048;
const MAX_UPSCALE_FACTOR = 3;

/** RCAS sharpness in stops: 0.0 is maximum sharpening, 2.0 is very mild. */
const RCAS_SHARPNESS_STOPS = 0.25;

/** Subtle monochromatic grain strength to restore organic print texture. */
const FILM_GRAIN_STRENGTH = 0.014;

const FULLSCREEN_VERTEX_SHADER = `#version 300 es
precision highp float;

out vec2 vUv;

void main() {
  vec2 pos = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  vUv = pos;
  gl_Position = vec4(pos * 2.0 - 1.0, 0.0, 1.0);
}
`;

/**
 * Pass 1: FSR 1.0 EASU (Edge Adaptive Spatial Upsampling).
 * Evaluates local gradient direction and anisotropy from a 12-tap neighborhood
 * and applies an edge-aligned elliptical Lanczos2-like filter with 2x2
 * min/max anti-ringing clamping.
 */
const EASU_FRAGMENT_SHADER = `#version 300 es
precision highp float;

uniform sampler2D uSource;
uniform vec2 uInputSize;
uniform vec2 uOutputSize;

in vec2 vUv;
out vec4 fragColor;

vec3 fetchTexel(ivec2 coord, ivec2 maxCoord) {
  return texelFetch(uSource, clamp(coord, ivec2(0), maxCoord), 0).rgb;
}

float luma(vec3 c) {
  return c.r * 0.5 + c.g + c.b * 0.5;
}

void accumulateDir(
  inout vec2 dir,
  inout float len,
  vec2 pp,
  bool biS,
  bool biT,
  bool biU,
  bool biV,
  float lA,
  float lB,
  float lC,
  float lD,
  float lE
) {
  float w = 0.0;
  if (biS) w = (1.0 - pp.x) * (1.0 - pp.y);
  if (biT) w = pp.x * (1.0 - pp.y);
  if (biU) w = (1.0 - pp.x) * pp.y;
  if (biV) w = pp.x * pp.y;

  float dc = lD - lC;
  float cb = lC - lB;
  float lenX = max(abs(dc), abs(cb));
  lenX = lenX > 0.0 ? 1.0 / lenX : 0.0;
  float dirX = lD - lB;
  dir.x += dirX * w;
  lenX = clamp(abs(dirX) * lenX, 0.0, 1.0);
  lenX *= lenX;
  len += lenX * w;

  float ec = lE - lC;
  float ca = lC - lA;
  float lenY = max(abs(ec), abs(ca));
  lenY = lenY > 0.0 ? 1.0 / lenY : 0.0;
  float dirY = lE - lA;
  dir.y += dirY * w;
  lenY = clamp(abs(dirY) * lenY, 0.0, 1.0);
  lenY *= lenY;
  len += lenY * w;
}

void accumulateTap(
  inout vec3 accColor,
  inout float accWeight,
  vec2 offset,
  vec2 dir,
  vec2 len2,
  float lob,
  float clp,
  vec3 color
) {
  vec2 v;
  v.x = offset.x * dir.x + offset.y * dir.y;
  v.y = offset.x * (-dir.y) + offset.y * dir.x;
  v *= len2;
  float d2 = min(dot(v, v), clp);
  float wB = 0.4 * d2 - 1.0;
  float wA = lob * d2 - 1.0;
  wB *= wB;
  wA *= wA;
  wB = 1.5625 * wB - 0.5625;
  float w = wB * wA;
  accColor += color * w;
  accWeight += w;
}

void main() {
  ivec2 maxCoord = ivec2(uInputSize) - ivec2(1);
  vec2 pp = vUv * uInputSize - vec2(0.5);
  vec2 fp = floor(pp);
  pp -= fp;
  ivec2 base = ivec2(fp);

  // 12-tap neighborhood:
  //     b c
  //   e f g h
  //   i j k l
  //     n o
  vec3 b = fetchTexel(base + ivec2(0, -1), maxCoord);
  vec3 c = fetchTexel(base + ivec2(1, -1), maxCoord);
  vec3 e = fetchTexel(base + ivec2(-1, 0), maxCoord);
  vec3 f = fetchTexel(base + ivec2(0, 0), maxCoord);
  vec3 g = fetchTexel(base + ivec2(1, 0), maxCoord);
  vec3 h = fetchTexel(base + ivec2(2, 0), maxCoord);
  vec3 i = fetchTexel(base + ivec2(-1, 1), maxCoord);
  vec3 j = fetchTexel(base + ivec2(0, 1), maxCoord);
  vec3 k = fetchTexel(base + ivec2(1, 1), maxCoord);
  vec3 l = fetchTexel(base + ivec2(2, 1), maxCoord);
  vec3 n = fetchTexel(base + ivec2(0, 2), maxCoord);
  vec3 o = fetchTexel(base + ivec2(1, 2), maxCoord);

  float bL = luma(b);
  float cL = luma(c);
  float eL = luma(e);
  float fL = luma(f);
  float gL = luma(g);
  float hL = luma(h);
  float iL = luma(i);
  float jL = luma(j);
  float kL = luma(k);
  float lL = luma(l);
  float nL = luma(n);
  float oL = luma(o);

  vec2 dir = vec2(0.0);
  float len = 0.0;
  accumulateDir(dir, len, pp, true, false, false, false, bL, eL, fL, gL, jL);
  accumulateDir(dir, len, pp, false, true, false, false, cL, fL, gL, hL, kL);
  accumulateDir(dir, len, pp, false, false, true, false, fL, iL, jL, kL, nL);
  accumulateDir(dir, len, pp, false, false, false, true, gL, jL, kL, lL, oL);

  float dirR = dot(dir, dir);
  bool isZero = dirR < (1.0 / 32768.0);
  dirR = isZero ? 1.0 : inversesqrt(dirR);
  dir = isZero ? vec2(1.0, 0.0) : dir * dirR;

  len = len * 0.5;
  len *= len;

  float stretch = dot(dir, dir) / max(abs(dir.x), abs(dir.y));
  vec2 len2 = vec2(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
  float lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
  float clp = 1.0 / lob;

  vec3 min4 = min(min(f, g), min(j, k));
  vec3 max4 = max(max(f, g), max(j, k));

  vec3 accColor = vec3(0.0);
  float accWeight = 0.0;
  accumulateTap(accColor, accWeight, vec2(0.0, -1.0) - pp, dir, len2, lob, clp, b);
  accumulateTap(accColor, accWeight, vec2(1.0, -1.0) - pp, dir, len2, lob, clp, c);
  accumulateTap(accColor, accWeight, vec2(-1.0, 0.0) - pp, dir, len2, lob, clp, e);
  accumulateTap(accColor, accWeight, vec2(0.0, 0.0) - pp, dir, len2, lob, clp, f);
  accumulateTap(accColor, accWeight, vec2(1.0, 0.0) - pp, dir, len2, lob, clp, g);
  accumulateTap(accColor, accWeight, vec2(2.0, 0.0) - pp, dir, len2, lob, clp, h);
  accumulateTap(accColor, accWeight, vec2(-1.0, 1.0) - pp, dir, len2, lob, clp, i);
  accumulateTap(accColor, accWeight, vec2(0.0, 1.0) - pp, dir, len2, lob, clp, j);
  accumulateTap(accColor, accWeight, vec2(1.0, 1.0) - pp, dir, len2, lob, clp, k);
  accumulateTap(accColor, accWeight, vec2(2.0, 1.0) - pp, dir, len2, lob, clp, l);
  accumulateTap(accColor, accWeight, vec2(0.0, 2.0) - pp, dir, len2, lob, clp, n);
  accumulateTap(accColor, accWeight, vec2(1.0, 2.0) - pp, dir, len2, lob, clp, o);

  vec3 result = clamp(accColor / max(accWeight, 1e-5), min4, max4);
  fragColor = vec4(result, 1.0);
}
`;

/**
 * Pass 2: FSR 1.0 RCAS (Robust Contrast Adaptive Sharpening) + fine grain.
 * Sharpens soft painted detail while clamping high-contrast edges to avoid
 * halos and JPEG ringing, then applies subtle luminance-weighted print grain.
 */
const RCAS_FRAGMENT_SHADER = `#version 300 es
precision highp float;

uniform sampler2D uEasu;
uniform vec2 uOutputSize;
uniform float uSharpness;
uniform float uGrain;

in vec2 vUv;
out vec4 fragColor;

float luma(vec3 c) {
  return c.r * 0.5 + c.g + c.b * 0.5;
}

float hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

void main() {
  ivec2 maxCoord = ivec2(uOutputSize) - ivec2(1);
  ivec2 sp = clamp(ivec2(gl_FragCoord.xy), ivec2(0), maxCoord);

  vec3 b = texelFetch(uEasu, clamp(sp + ivec2(0, -1), ivec2(0), maxCoord), 0).rgb;
  vec3 d = texelFetch(uEasu, clamp(sp + ivec2(-1, 0), ivec2(0), maxCoord), 0).rgb;
  vec3 e = texelFetch(uEasu, sp, 0).rgb;
  vec3 f = texelFetch(uEasu, clamp(sp + ivec2(1, 0), ivec2(0), maxCoord), 0).rgb;
  vec3 h = texelFetch(uEasu, clamp(sp + ivec2(0, 1), ivec2(0), maxCoord), 0).rgb;

  float bL = luma(b);
  float dL = luma(d);
  float eL = luma(e);
  float fL = luma(f);
  float hL = luma(h);

  // Noise detection suppresses sharpening on noisy/compressed patches.
  float nz = 0.25 * (bL + dL + fL + hL) - eL;
  float rangeL = max(max(max(bL, dL), max(eL, fL)), hL) -
                 min(min(min(bL, dL), min(eL, fL)), hL);
  nz = clamp(abs(nz) / max(rangeL, 1e-5), 0.0, 1.0);
  nz = -0.5 * nz + 1.0;

  vec3 mn4 = min(min(b, d), min(f, h));
  vec3 mx4 = max(max(b, d), max(f, h));

  vec3 hitMin = min(mn4, e) / max(4.0 * mx4, vec3(1e-5));
  vec3 hitMax = (1.0 - max(mx4, e)) / min(4.0 * mn4 - 4.0, vec3(-1e-5));
  vec3 lobeRgb = max(-hitMin, hitMax);
  float lobe = max(
    -0.1875,
    min(max(lobeRgb.r, max(lobeRgb.g, lobeRgb.b)), 0.0)
  ) * uSharpness * nz;

  vec3 color = (lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0);

  // Subtle monochromatic grain weighted toward midtones so blacks stay clean.
  float lum = dot(color, vec3(0.2126, 0.7152, 0.0722));
  float midtoneWeight = smoothstep(0.03, 0.22, lum) * (1.0 - smoothstep(0.78, 0.98, lum));
  float grain = (hash12(gl_FragCoord.xy) - 0.5) * 2.0 * uGrain * midtoneWeight;
  color = clamp(color + vec3(grain), 0.0, 1.0);

  fragColor = vec4(color, 1.0);
}
`;

function compileShader(
  gl: WebGL2RenderingContext,
  type: number,
  source: string,
): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    console.error("Backdrop upscaler shader compile failed:", gl.getShaderInfoLog(shader));
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

function linkProgram(
  gl: WebGL2RenderingContext,
  vertexSource: string,
  fragmentSource: string,
): WebGLProgram | null {
  const vs = compileShader(gl, gl.VERTEX_SHADER, vertexSource);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, fragmentSource);
  if (!vs || !fs) {
    if (vs) gl.deleteShader(vs);
    if (fs) gl.deleteShader(fs);
    return null;
  }
  const program = gl.createProgram();
  if (!program) {
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    console.error("Backdrop upscaler program link failed:", gl.getProgramInfoLog(program));
    gl.deleteProgram(program);
    return null;
  }
  return program;
}

function computeTargetDimensions(
  sourceWidth: number,
  sourceHeight: number,
): { width: number; height: number } | null {
  const sourceLongEdge = Math.max(sourceWidth, sourceHeight);
  if (sourceLongEdge <= 0 || sourceLongEdge >= MIN_UPSCALE_SOURCE_LONG_EDGE) {
    return null;
  }
  const dpr = typeof window !== "undefined" ? Math.min(window.devicePixelRatio || 1, 1.5) : 1;
  const viewportLongEdge =
    typeof window !== "undefined"
      ? Math.max(window.innerWidth, window.innerHeight) * dpr
      : MAX_TARGET_LONG_EDGE;
  const desiredLongEdge = Math.min(
    MAX_TARGET_LONG_EDGE,
    Math.max(MIN_UPSCALE_SOURCE_LONG_EDGE, Math.round(viewportLongEdge)),
  );
  const scale = Math.min(MAX_UPSCALE_FACTOR, desiredLongEdge / sourceLongEdge);
  if (scale <= 1.05) return null;
  return {
    width: Math.round(sourceWidth * scale),
    height: Math.round(sourceHeight * scale),
  };
}

/**
 * Upscales a low-resolution decoded backdrop image (such as a Scryfall
 * `art_crop`) using a single-shot WebGL2 FSR 1.0 (EASU + RCAS) pass and
 * returns a lightweight 2D canvas holding the upscaled pixels, or `null` if
 * upscaling is unnecessary or unavailable.
 */
export function upscaleBackdropToCanvas(
  image: HTMLImageElement,
): HTMLCanvasElement | null {
  const target = computeTargetDimensions(image.naturalWidth, image.naturalHeight);
  if (!target) return null;

  const glCanvas = document.createElement("canvas");
  glCanvas.width = target.width;
  glCanvas.height = target.height;

  const gl = glCanvas.getContext("webgl2", {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    preserveDrawingBuffer: true,
  });
  if (!gl) return null;

  let easuProgram: WebGLProgram | null = null;
  let rcasProgram: WebGLProgram | null = null;
  let sourceTexture: WebGLTexture | null = null;
  let easuTexture: WebGLTexture | null = null;
  let easuFbo: WebGLFramebuffer | null = null;
  let vao: WebGLVertexArrayObject | null = null;

  try {
    easuProgram = linkProgram(gl, FULLSCREEN_VERTEX_SHADER, EASU_FRAGMENT_SHADER);
    rcasProgram = linkProgram(gl, FULLSCREEN_VERTEX_SHADER, RCAS_FRAGMENT_SHADER);
    if (!easuProgram || !rcasProgram) return null;

    vao = gl.createVertexArray();
    gl.bindVertexArray(vao);

    sourceTexture = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, sourceTexture);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 1);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);

    easuTexture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, easuTexture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      target.width,
      target.height,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      null,
    );

    easuFbo = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, easuFbo);
    gl.framebufferTexture2D(
      gl.FRAMEBUFFER,
      gl.COLOR_ATTACHMENT0,
      gl.TEXTURE_2D,
      easuTexture,
      0,
    );
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
      console.error("Backdrop upscaler framebuffer incomplete.");
      return null;
    }

    // Pass 1: EASU into intermediate framebuffer.
    gl.viewport(0, 0, target.width, target.height);
    gl.useProgram(easuProgram);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, sourceTexture);
    gl.uniform1i(gl.getUniformLocation(easuProgram, "uSource"), 0);
    gl.uniform2f(
      gl.getUniformLocation(easuProgram, "uInputSize"),
      image.naturalWidth,
      image.naturalHeight,
    );
    gl.uniform2f(
      gl.getUniformLocation(easuProgram, "uOutputSize"),
      target.width,
      target.height,
    );
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // Pass 2: RCAS + subtle grain to default framebuffer.
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, target.width, target.height);
    gl.useProgram(rcasProgram);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, easuTexture);
    gl.uniform1i(gl.getUniformLocation(rcasProgram, "uEasu"), 0);
    gl.uniform2f(
      gl.getUniformLocation(rcasProgram, "uOutputSize"),
      target.width,
      target.height,
    );
    gl.uniform1f(
      gl.getUniformLocation(rcasProgram, "uSharpness"),
      2 ** -RCAS_SHARPNESS_STOPS,
    );
    gl.uniform1f(gl.getUniformLocation(rcasProgram, "uGrain"), FILM_GRAIN_STRENGTH);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.finish();

    const output = document.createElement("canvas");
    output.width = target.width;
    output.height = target.height;
    const ctx2d = output.getContext("2d", { alpha: false });
    if (!ctx2d) return null;
    ctx2d.drawImage(glCanvas, 0, 0);
    return output;
  } catch (error: unknown) {
    console.error("Backdrop WebGL2 upscaling failed; falling back to source image.", error);
    return null;
  } finally {
    if (easuFbo) gl.deleteFramebuffer(easuFbo);
    if (easuTexture) gl.deleteTexture(easuTexture);
    if (sourceTexture) gl.deleteTexture(sourceTexture);
    if (easuProgram) gl.deleteProgram(easuProgram);
    if (rcasProgram) gl.deleteProgram(rcasProgram);
    if (vao) gl.deleteVertexArray(vao);
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
