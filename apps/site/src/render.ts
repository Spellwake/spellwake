import { makeStrands, shards } from "./fields";
import { strandVertex, colorFragment, fullVertex, glowFragment, atmosphereFragment } from "./threads";
import { glassVertex, glassFragment } from "./glass";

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
  function mesh(vertices: Float32Array, components: number, indices?: Uint32Array) {
    const vao = gl!.createVertexArray();
    gl!.bindVertexArray(vao);
    gl!.bindBuffer(gl!.ARRAY_BUFFER, gl!.createBuffer());
    gl!.bufferData(gl!.ARRAY_BUFFER, vertices, gl!.STATIC_DRAW);
    gl!.enableVertexAttribArray(0);
    gl!.enableVertexAttribArray(1);
    gl!.vertexAttribPointer(0, 4, gl!.FLOAT, false, components * 4, 0);
    gl!.vertexAttribPointer(1, components - 4, gl!.FLOAT, false, components * 4, 16);
    if (indices) {
      gl!.bindBuffer(gl!.ELEMENT_ARRAY_BUFFER, gl!.createBuffer());
      gl!.bufferData(gl!.ELEMENT_ARRAY_BUFFER, indices, gl!.STATIC_DRAW);
    }
    gl!.bindVertexArray(null);
    return () => {
      gl!.bindVertexArray(vao);
      if (indices) gl!.drawElements(gl!.LINE_STRIP, indices.length, gl!.UNSIGNED_INT, 0);
      else gl!.drawArrays(gl!.TRIANGLES, 0, vertices.length / components);
      gl!.bindVertexArray(null);
    };
  }
  const { vertices, indices, raster } = makeStrands(mark, still, compact);
  const drawThreads = mesh(vertices, 8, indices);
  const ratio = still.naturalWidth / still.naturalHeight;
  const drawGlass = mesh(shards(ratio, compact), 6);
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
  const logo = texture();
  // Filter coverage with the pigment to keep tapered tips sharp at small sizes.
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, raster);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.generateMipmap(gl.TEXTURE_2D);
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
  function resize() {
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
    };
    bind(null, width, height);
    gl!.clear(mask);
    if (chapter > 0 && chapter < 0.95) {
      common(glass);
      glass.sample("movie", filmTexture);
      const live = film.readyState >= 2;
      const now = live ? film.currentTime : -2;
      if (now !== lastFrame) {
        gl!.texImage2D(gl!.TEXTURE_2D, 0, gl!.RGBA, gl!.RGBA, gl!.UNSIGNED_BYTE, live ? film : still);
        lastFrame = now;
      }
      gl!.enable(gl!.DEPTH_TEST);
      gl!.enable(gl!.BLEND);
      gl!.blendFunc(gl!.ONE, gl!.ONE_MINUS_SRC_ALPHA);
      drawGlass();
      gl!.disable(gl!.BLEND);
      gl!.disable(gl!.DEPTH_TEST);
    }
    if (
      (chapter > 0.9 && finish === 0 && (chapter <= 2.12 || chapter >= 2.88)) ||
      (chapter === 0 && time > 8.4)
    )
      return;
    bind(lines.fb, width, height);
    gl!.clear(gl!.COLOR_BUFFER_BIT);
    common(silk);
    silk.array("pointer[0]", pointer);
    silk.sample("logo", logo, 2);
    gl!.enable(gl!.BLEND);
    gl!.blendFunc(gl!.ONE, gl!.ONE);
    drawThreads();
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
    composite.sample("logo", logo, 2);
    composite.array("pointer[0]", pointer);
    gl!.enable(gl!.BLEND);
    gl!.blendFunc(gl!.ONE, gl!.ONE_MINUS_SRC_ALPHA);
    fullscreen();
    gl!.disable(gl!.BLEND);
  }
  return { draw, resize };
}
