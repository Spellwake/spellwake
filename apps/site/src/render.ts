import { count, cutFilm, labelTargets, ribbonRanges } from "./fields";
import { inkFragment } from "./ink";
import { strandVertex, colorFragment, fullVertex, glowFragment, atmosphereFragment } from "./threads";
import { glassVertex, glassFragment } from "./glass";

export const SWEEP = 8.1;
export type Scene = {
  time: number;
  clockTime: number;
  chapter: number;
  finish: number;
  pointer: Float32Array;
};

export function createRenderer(
  canvas: HTMLCanvasElement,
  mark: HTMLImageElement,
  still: HTMLImageElement,
  film: HTMLVideoElement,
) {
  const gl = canvas.getContext("webgl2", {
    alpha: true,
    antialias: true,
    depth: true,
    premultipliedAlpha: true,
    powerPreference: "high-performance",
  });
  if (!gl) throw new Error("WebGL 2 is unavailable");
  const compact = matchMedia("(pointer: coarse)").matches || innerWidth < 700;
  function program(vertex: string, fragment: string) {
    const p = gl!.createProgram()!;
    for (const [type, src] of [
      [gl!.VERTEX_SHADER, vertex],
      [gl!.FRAGMENT_SHADER, fragment],
    ] as const) {
      const shader = gl!.createShader(type)!;
      gl!.shaderSource(shader, src);
      gl!.compileShader(shader);
      if (!gl!.getShaderParameter(shader, gl!.COMPILE_STATUS)) throw new Error(gl!.getShaderInfoLog(shader)!);
      gl!.attachShader(p, shader);
      gl!.deleteShader(shader);
    }
    gl!.linkProgram(p);
    if (!gl!.getProgramParameter(p, gl!.LINK_STATUS)) throw new Error(gl!.getProgramInfoLog(p)!);
    const locations = new Map<string, WebGLUniformLocation | null>();
    function at(key: string) {
      if (!locations.has(key)) locations.set(key, gl!.getUniformLocation(p, key));
      return locations.get(key)!;
    }
    return {
      use() {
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
      sample(key: string, map: WebGLTexture, unit = 0) {
        gl!.activeTexture(gl!.TEXTURE0 + unit);
        gl!.bindTexture(gl!.TEXTURE_2D, map);
        gl!.uniform1i(at(key), unit);
      },
    };
  }
  const silk = program(strandVertex, colorFragment),
    composite = program(fullVertex, atmosphereFragment);
  const glass = program(glassVertex, glassFragment),
    blur = program(fullVertex, glowFragment);

  const ink = program(fullVertex, inkFragment);
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const geometry = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, geometry);
  gl.bufferData(gl.ARRAY_BUFFER, cutFilm(), gl.STATIC_DRAW);
  for (let i = 0; i < 3; i++) {
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i, 4, gl.FLOAT, false, 48, i * 16);
    gl.vertexAttribDivisor(i, 1);
  }
  const labels = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, labels);
  gl.enableVertexAttribArray(3);
  gl.vertexAttribPointer(3, 2, gl.FLOAT, false, 8, 0);
  gl.vertexAttribDivisor(3, 1);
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
    glow = buffer();
  let width = 0,
    height = 0,
    smallW = 0,
    smallH = 0,
    lastFrame = -1;
  const bind = (fb: WebGLFramebuffer | null, w: number, h: number) => {
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.viewport(0, 0, w, h);
  };
  function layout() {
    gl!.bindBuffer(gl!.ARRAY_BUFFER, labels);
    gl!.bufferData(gl!.ARRAY_BUFFER, labelTargets(), gl!.STATIC_DRAW);
  }
  function resize() {
    layout();
    const dpr = Math.min(
      devicePixelRatio,
      compact ? 1.75 : 1.5,
      Math.sqrt((compact ? 1100000 : 2500000) / (innerWidth * innerHeight)),
    );
    canvas.width = width = Math.round(innerWidth * dpr);
    canvas.height = height = Math.round(innerHeight * dpr);
    smallW = Math.ceil(width / 4);
    smallH = Math.ceil(height / 4);
    for (const box of [lines, soft, glow]) {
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
  void document.fonts.ready.then(layout);
  gl.clearColor(0, 0, 0, 0);
  const fullscreen = () => gl.drawArrays(gl.TRIANGLES, 0, 3);
  const mask = gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT;
  function draw(state: Scene) {
    const { time, clockTime, chapter, finish, pointer } = state;
    const aspect = innerWidth / innerHeight;
    const filmHeight = aspect <= 1 ? aspect / ratio : Math.max(1, aspect / ratio);
    const common = (pass: typeof silk) => {
      pass.use();
      for (const [k, v] of Object.entries({ time, clockTime, chapter, finish, aspect })) pass.scalar(k, v);
      pass.pair("extent", filmHeight * ratio, filmHeight);
      pass.array("pointer[0]", pointer);
    };
    bind(null, width, height);
    gl!.clear(mask);
    const atFilm = chapter === 0 && time >= SWEEP;
    const shattering = chapter > 0 && chapter < 0.95;
    if (atFilm || shattering || (chapter === 0 && time > 5.17)) {
      const pass = atFilm ? ink : glass;
      common(pass);
      pass.sample("movie", filmTexture);
      const live = film.readyState >= 2;
      const frame = live ? film.getVideoPlaybackQuality?.().totalVideoFrames || film.currentTime : -2;
      if (frame !== lastFrame) {
        gl!.texImage2D(gl!.TEXTURE_2D, 0, gl!.RGBA, gl!.RGBA, gl!.UNSIGNED_BYTE, live ? film : still);
        lastFrame = frame;
      }
      if (atFilm) {
        // Limit the edge detector to the bounding box of the pointer trail.
        const xs = [pointer[0]],
          ys = [pointer[1]];
        for (let j = 3; j < pointer.length; j += 3) {
          if (pointer[j + 2] > 0.002) {
            xs.push(pointer[j]);
            ys.push(pointer[j + 1]);
          }
        }
        const left = Math.floor((Math.min(...xs) - 0.22) * height + width / 2);
        const bottom = Math.floor((0.5 - Math.max(...ys) - 0.22) * height);
        gl!.enable(gl!.SCISSOR_TEST);
        gl!.scissor(
          left,
          bottom,
          Math.ceil((Math.max(...xs) + 0.22) * height + width / 2) - left,
          Math.ceil((0.72 - Math.min(...ys)) * height) - bottom,
        );
        fullscreen();
        gl!.disable(gl!.SCISSOR_TEST);
        return;
      }
      glass.sample("paths", paths, 2);
      gl!.enable(gl!.DEPTH_TEST);
      gl!.enable(gl!.BLEND);
      gl!.blendFunc(gl!.ONE, gl!.ONE_MINUS_SRC_ALPHA);
      gl!.bindVertexArray(vao);
      gl!.drawArraysInstanced(gl!.TRIANGLES, 0, 6, count);
      gl!.bindVertexArray(null);
      gl!.disable(gl!.BLEND);
      gl!.disable(gl!.DEPTH_TEST);
      if (shattering || time >= 6.15) return;
    }
    bind(lines.fb, width, height);
    gl!.clear(gl!.COLOR_BUFFER_BIT);
    common(silk);
    silk.sample("paths", paths, 2);
    gl!.enable(gl!.BLEND);
    gl!.blendFunc(gl!.ONE, gl!.ONE);
    gl!.bindVertexArray(vao);
    gl!.drawArraysInstanced(gl!.LINE_STRIP, 0, 9, chapter > 2 && chapter < 3 ? 6000 : count);
    gl!.bindVertexArray(null);
    gl!.disable(gl!.BLEND);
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
  return { draw, resize };
}
