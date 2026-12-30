import { count, projectedHeight, particleSeeds, cachedContours, openingTargets, ribbonRanges } from "./fields";
import {
  MARK_RELEASE,
  STRANDS_END,
  markLayout,
  strandVertex,
  colorFragment,
  fullVertex,
  glowFragment,
  atmosphereFragment,
} from "./threads";
import { trailCapacity, burnRadius } from "./trail";
import { SCROLL_BURN_END, burnVertex, burnFragment, scrollBurnFragment } from "./burn";
import { particleVertex, particleFragment, surfaceFragment } from "./particles";

export const SWEEP = 8.1;
export type Scene = {
  time: number;
  clockTime: number;
  chapter: number;
  finish: number;
  pointer: Float32Array;
  bursts: Float32Array;
  ignitions: Float32Array | null;
};

export function openingContext(canvas: HTMLCanvasElement) {
  const gl = canvas.getContext("webgl2", {
    alpha: true,
    antialias: true,
    depth: false,
    premultipliedAlpha: true,
    powerPreference: "high-performance",
  });
  if (!gl) throw new Error("WebGL 2 is unavailable");
  return gl;
}

export function createRenderer(
  gl: WebGL2RenderingContext,
  mark: HTMLImageElement,
  still: HTMLImageElement,
  film: HTMLVideoElement,
) {
  const canvas = gl.canvas;
  const compact = matchMedia("(pointer: coarse)").matches || innerWidth < 700;
  // Submit shader compilation and program linking without querying status up front
  // so ANGLE can compile shaders concurrently on worker threads instead of stalling
  // the main thread before frame 0. Status is verified lazily on first use.
  function program(vertex: string, fragment: string) {
    const p = gl!.createProgram()!;
    const shaders: WebGLShader[] = [];
    for (const [type, src] of [
      [gl!.VERTEX_SHADER, vertex],
      [gl!.FRAGMENT_SHADER, fragment],
    ] as const) {
      const shader = gl!.createShader(type)!;
      gl!.shaderSource(shader, src);
      gl!.compileShader(shader);
      gl!.attachShader(p, shader);
      shaders.push(shader);
    }
    gl!.linkProgram(p);
    let verified = false;
    const locations = new Map<string, WebGLUniformLocation | null>();
    function verify() {
      if (verified) return;
      verified = true;
      const ok = gl!.getProgramParameter(p, gl!.LINK_STATUS);
      if (!ok) {
        const shaderLog = shaders
          .map((s) => (!gl!.getShaderParameter(s, gl!.COMPILE_STATUS) ? gl!.getShaderInfoLog(s) : ""))
          .filter(Boolean)
          .join("\n");
        const programLog = gl!.getProgramInfoLog(p) || "";
        for (const s of shaders) gl!.deleteShader(s);
        throw new Error(shaderLog || programLog || "Shader link failed");
      }
      for (const s of shaders) gl!.deleteShader(s);
    }
    function at(key: string) {
      if (!locations.has(key)) locations.set(key, gl!.getUniformLocation(p, key));
      return locations.get(key)!;
    }
    return {
      use() {
        verify();
        gl!.useProgram(p);
      },
      scalar(key: string, v: number) {
        gl!.uniform1f(at(key), v);
      },
      pair(key: string, x: number, y: number) {
        gl!.uniform2f(at(key), x, y);
      },
      array(key: string, v: Float32Array) {
        gl!.uniform3fv(at(key), v);
      },
      array4(key: string, v: Float32Array) {
        gl!.uniform4fv(at(key), v);
      },
      sample(key: string, map: WebGLTexture, unit = 0) {
        gl!.activeTexture(gl!.TEXTURE0 + unit);
        gl!.bindTexture(gl!.TEXTURE_2D, map);
        gl!.uniform1i(at(key), unit);
      },
    };
  }
  type Program = ReturnType<typeof program>;
  // Phase 0: only compile the 3 passes needed for the opening strands up front.
  const silk = program(strandVertex, colorFragment);
  const blur = program(fullVertex, glowFragment);
  const composite = program(fullVertex, atmosphereFragment);
  // Phase 1 & 2 programs are kicked off in the background well before they are drawn.
  let particles: Program | undefined;
  let surface: Program | undefined;
  let spread: Program | undefined;
  let reveal: Program | undefined;
  function ensurePhase1() {
    if (!particles) particles = program(particleVertex, particleFragment);
    if (!surface) surface = program(fullVertex, surfaceFragment);
  }
  function ensurePhase2() {
    if (!spread) spread = program(burnVertex, burnFragment);
    if (!reveal) reveal = program(fullVertex, scrollBurnFragment);
  }
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const geometry = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, geometry);
  const strands = particleSeeds();
  gl.bufferData(gl.ARRAY_BUFFER, strands, gl.STATIC_DRAW);
  for (let i = 0; i < 2; i++) {
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i, 4, gl.FLOAT, false, 32, i * 16);
    gl.vertexAttribDivisor(i, 1);
  }
  const targets = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, targets);
  gl.bufferData(gl.ARRAY_BUFFER, strands.byteLength, gl.STATIC_DRAW);
  for (const i of [2, 3]) {
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i, 4, gl.FLOAT, false, 32, (i - 2) * 16);
    gl.vertexAttribDivisor(i, 1);
  }
  gl.bindVertexArray(null);
  const ratio = still.naturalWidth / still.naturalHeight;
  function texture() {
    const map = gl!.createTexture()!;
    gl!.bindTexture(gl!.TEXTURE_2D, map);
    for (const param of [gl!.TEXTURE_MAG_FILTER, gl!.TEXTURE_MIN_FILTER])
      gl!.texParameteri(gl!.TEXTURE_2D, param, gl!.LINEAR);
    for (const param of [gl!.TEXTURE_WRAP_S, gl!.TEXTURE_WRAP_T])
      gl!.texParameteri(gl!.TEXTURE_2D, param, gl!.CLAMP_TO_EDGE);
    return map;
  }
  const filmTexture = texture();

  const paths = texture();
  const pathData = ribbonRanges(mark);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, pathData.rows, 2, 0, gl.RGBA, gl.FLOAT, pathData.paths);
  function buffer() {
    const map = texture(),
      fb = gl!.createFramebuffer();
    gl!.bindFramebuffer(gl!.FRAMEBUFFER, fb);
    gl!.framebufferTexture2D(gl!.FRAMEBUFFER, gl!.COLOR_ATTACHMENT0, gl!.TEXTURE_2D, map, 0);
    return { map, fb };
  }
  const lines = buffer(),
    soft = buffer(),
    glow = buffer(),
    trail = buffer();
  const strength = gl.createRenderbuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, trail.fb);
  gl.bindRenderbuffer(gl.RENDERBUFFER, strength);
  gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, strength);
  gl.clearDepth(0);
  gl.depthFunc(gl.GREATER);
  let width = 0,
    height = 0,
    smallW = 0,
    smallH = 0,
    lastFrame = -1;
  const bind = (fb: WebGLFramebuffer | null, w: number, h: number) => {
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.viewport(0, 0, w, h);
  };
  let targetsDirty = true;
  let contoursWarmed = false;
  let fontsReady = false;
  function resize() {
    targetsDirty = true;
    const dpr = Math.min(
      devicePixelRatio,
      compact ? 1.75 : 1.5,
      Math.sqrt((compact ? 1100000 : 2500000) / (innerWidth * innerHeight)),
    );
    canvas.width = width = Math.round(innerWidth * dpr);
    canvas.height = height = Math.round(innerHeight * dpr);
    smallW = Math.ceil(width / 4);
    smallH = Math.ceil(height / 4);
    gl!.bindRenderbuffer(gl!.RENDERBUFFER, strength);
    gl!.renderbufferStorage(gl!.RENDERBUFFER, gl!.DEPTH_COMPONENT16, smallW, smallH);
    for (const box of [lines, soft, glow, trail]) {
      gl!.bindTexture(gl!.TEXTURE_2D, box.map);
      gl!.texImage2D(
        gl!.TEXTURE_2D,
        0,
        gl!.RGBA8,
        box === lines ? width : smallW,
        box === lines ? height : smallH,
        0,
        gl!.RGBA,
        gl!.UNSIGNED_BYTE,
        null,
      );
    }
  }
  resize();
  void document.fonts.ready.then(() => {
    fontsReady = true;
    targetsDirty = true;
  });
  gl.clearColor(0, 0, 0, 0);
  const fullscreen = () => gl.drawArrays(gl.TRIANGLES, 0, 3);
  const videoFrame = () =>
    film.readyState < 2 ? -2 : film.getVideoPlaybackQuality?.().totalVideoFrames || film.currentTime;
  const hasNewFrame = () => videoFrame() !== lastFrame;
  function draw(state: Scene) {
    const { time, clockTime, chapter, finish, pointer } = state;
    // Start compiling the launch and scroll-burn shaders asynchronously once the opening strands are running.
    if (!particles && time > 0.6 && time < SWEEP) ensurePhase1();
    if (!spread && (time > 2.0 || time >= SWEEP)) ensurePhase2();
    // Spread contour sampling and target upload across separate frames well before launch,
    // waiting for fonts so control labels are only rasterized once.
    if (!contoursWarmed && time > 1.2 && time < SWEEP) {
      cachedContours(still, 640);
      contoursWarmed = true;
    } else if (targetsDirty && time < SWEEP && ((time > 1.8 && fontsReady) || time > 3.2)) {
      gl!.bindBuffer(gl!.ARRAY_BUFFER, targets);
      gl!.bufferSubData(gl!.ARRAY_BUFFER, 0, openingTargets(still, strands));
      targetsDirty = false;
    }
    const aspect = innerWidth / innerHeight;
    const filmHeight = projectedHeight(aspect, ratio);
    const common = (pass: typeof silk) => {
      pass.use();
      for (const [k, v] of Object.entries({ time, clockTime, chapter, finish, aspect })) pass.scalar(k, v);
      pass.pair("extent", filmHeight * ratio, filmHeight);
      pass.array("pointer[0]", pointer);
      if (pass === silk || pass === particles) {
        const { size, centerY } = markLayout(aspect, chapter);
        pass.pair("mark", size, centerY);
      }
    };
    bind(null, width, height);
    gl!.clear(gl!.COLOR_BUFFER_BIT);
    const playback = time >= SWEEP && chapter === 0 && !state.ignitions;
    const burning = !playback && time >= SWEEP && chapter < SCROLL_BURN_END;
    if (burning || (chapter === 0 && time > MARK_RELEASE)) {
      ensurePhase1();
      const radius = burnRadius(aspect, filmHeight);
      if (burning) {
        ensurePhase2();
        bind(trail.fb, smallW, smallH);
        gl!.clear(gl!.COLOR_BUFFER_BIT | gl!.DEPTH_BUFFER_BIT);
        gl!.enable(gl!.DEPTH_TEST);
        if (chapter > 0) {
          common(reveal!);
          reveal!.scalar("burnRadius", radius);
          fullscreen();
        }
        // Let an existing pointer burn merge into the advancing edge.
        if (state.ignitions) {
          common(spread!);
          spread!.array("ignitions[0]", state.ignitions);
          spread!.scalar("burnRadius", radius);
          gl!.drawArraysInstanced(gl!.TRIANGLE_STRIP, 0, 4, trailCapacity);
        }
        gl!.disable(gl!.DEPTH_TEST);
        bind(null, width, height);
      }
      const prepare = (pass: typeof silk) => {
        common(pass);
        pass.sample("heatMap", trail.map, 1);
        pass.sample("movie", filmTexture);
        pass.scalar("burnRadius", radius);
        pass.scalar("burning", burning ? 1 : 0);
      };
      prepare(surface!);
      surface!.scalar("playback", playback ? 1 : 0);
      const frame = videoFrame();
      if (frame !== lastFrame) {
        gl!.texImage2D(gl!.TEXTURE_2D, 0, gl!.RGBA, gl!.RGBA, gl!.UNSIGNED_BYTE, frame < 0 ? still : film);
        lastFrame = frame;
      }
      fullscreen();
      if (playback) return;

      // Let the burst inherit the same soft halo as the strands it leaves.
      if (!burning) {
        bind(lines.fb, width, height);
        gl!.clear(gl!.COLOR_BUFFER_BIT);
      }
      prepare(particles!);
      particles!.sample("paths", paths, 2);
      particles!.scalar("pixelScale", height / innerHeight);
      gl!.enable(gl!.BLEND);
      gl!.blendFunc(gl!.ONE, gl!.ONE_MINUS_SRC_ALPHA);
      gl!.bindVertexArray(vao);
      gl!.drawArraysInstanced(gl!.POINTS, 0, 2, count);
      gl!.bindVertexArray(null);
      gl!.disable(gl!.BLEND);
      if (burning) return;
    } else {
      bind(lines.fb, width, height);
      gl!.clear(gl!.COLOR_BUFFER_BIT);
    }
    if (chapter > 0 || time < STRANDS_END) {
      common(silk);
      silk.array4("bursts[0]", state.bursts);
      silk.sample("paths", paths, 2);
      gl!.enable(gl!.BLEND);
      gl!.blendFunc(gl!.ONE, gl!.ONE);
      gl!.bindVertexArray(vao);
      gl!.drawArraysInstanced(gl!.LINE_STRIP, 0, 9, chapter > 2 && chapter < 3 ? 6000 : count);
      gl!.bindVertexArray(null);
      gl!.disable(gl!.BLEND);
    }
    blur.use();
    bind(soft.fb, smallW, smallH);
    blur.sample("image", lines.map);
    blur.pair("direction", 1.22 / smallW, 0);
    fullscreen();
    bind(glow.fb, smallW, smallH);
    blur.sample("image", soft.map);
    blur.pair("direction", 0, 1.22 / smallH);
    fullscreen();
    bind(null, width, height);
    common(composite);
    composite.sample("lines", lines.map);
    composite.sample("glow", glow.map, 1);

    gl!.enable(gl!.BLEND);
    gl!.blendFunc(gl!.ONE, gl!.ONE_MINUS_SRC_ALPHA);
    fullscreen();
    gl!.disable(gl!.BLEND);
  }
  return { draw, resize, hasNewFrame };
}
