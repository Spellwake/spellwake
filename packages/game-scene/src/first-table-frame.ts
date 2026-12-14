import * as THREE from "three";

const frameBudgetMs = 6;

function nextFrame(signal: AbortSignal) {
  return new Promise<void>((resolve) => {
    const finish = () => {
      signal.removeEventListener("abort", finish);
      cancelAnimationFrame(frame);
      resolve();
    };
    const frame = requestAnimationFrame(finish);
    signal.addEventListener("abort", finish, { once: true });
  });
}

// A shader can be linked while earlier texture uploads and environment draws
// are still queued. A synchronous uniform query would wait for all of them.
type Queue = Pick<WebGL2RenderingContext, "fenceSync" | "flush" | "clientWaitSync" |
  "deleteSync" | "SYNC_GPU_COMMANDS_COMPLETE" | "TIMEOUT_EXPIRED">;

export async function drainUploads(gl: Queue, signal: AbortSignal) {
  if (signal.aborted) return;
  const fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  if (!fence) return;
  try {
    gl.flush();
    while (!signal.aborted && gl.clientWaitSync(fence, 0, 0) === gl.TIMEOUT_EXPIRED) {
      await nextFrame(signal);
    }
  } finally {
    gl.deleteSync(fence);
  }
}

type Program = {
  // Three uses isReady() internally for KHR_parallel_shader_compile.
  isReady?(): boolean;
  getUniforms(): unknown;
};

type Resources = {
  info: { programs: readonly Program[] | null };
  initTexture(texture: THREE.Texture): void;
};

/** KHR_parallel_shader_compile exposes link completion without a blocking query. */
export function hasPendingPrograms(renderer: Pick<Resources, "info">): boolean {
  return renderer.info.programs?.some((program) => program.isReady?.() === false) ?? false;
}

export async function prepareSurfaces(
  renderer: Pick<Resources, "initTexture">,
  scene: THREE.Scene,
  detailMaps: readonly THREE.Texture[],
  signal: AbortSignal,
) {
  // Keep each pass finite even if new cards arrive every frame. A retired
  // texture must never be uploaded again after its GPU allocation is freed.
  const textures = new Set<THREE.Texture>(detailMaps);
  const bounds = new Set<THREE.BufferGeometry>();
  scene.traverseVisible((node) => {
    if (!(node instanceof THREE.Mesh)) return;
    // Three uses the bounds for depth sorting even with culling disabled.
    if (!node.geometry.boundingSphere) bounds.add(node.geometry);
    const materials = Array.isArray(node.material) ? node.material : [node.material];
    for (const material of materials) {
      if (!material.visible) continue;
      for (const value of Object.values(material)) {
        if (value instanceof THREE.Texture) textures.add(value);
      }
    }
  });
  const retired = new Set<THREE.Texture>();
  const retire = (event: { target: THREE.Texture }) => { retired.add(event.target); };
  for (const texture of textures) texture.addEventListener("dispose", retire);
  try {
    let start = performance.now();
    for (const resource of [...textures, ...bounds]) {
      if (signal.aborted) return;
      if (resource instanceof THREE.Texture) {
        if (retired.has(resource) || !resource.image || Array.isArray(resource.image) ||
            resource.isRenderTargetTexture || resource.version === 0) continue;
        renderer.initTexture(resource);
      } else {
        resource.computeBoundingSphere();
      }
      if (performance.now() - start >= frameBudgetMs) {
        await nextFrame(signal);
        start = performance.now();
      }
    }
  } finally {
    for (const texture of textures) texture.removeEventListener("dispose", retire);
  }
}

// compileAsync links programs but leaves uniform and attribute reflection to
// the first draw. Prime Three's cache for every live material variant before
// any shadow or color pass can enqueue expensive work ahead of that lookup.
export async function preparePrograms(
  renderer: Pick<Resources, "info">,
  signal: AbortSignal,
  gl: Pick<WebGLRenderingContext, "isContextLost">,
  refresh?: () => void,
) {
  const prepared = new Set<Program>();
  // Limit refreshes to the opening scene. Continuous gameplay updates must
  // never hold the table behind the loader.
  let refreshes = 0;
  let pending = new Set(renderer.info.programs);
  while (!signal.aborted && !gl.isContextLost()) {
    const start = performance.now();
    for (const program of pending) {
      if (!renderer.info.programs?.includes(program)) {
        pending.delete(program);
        continue;
      }
      if (program.isReady?.() === false) continue;
      program.getUniforms();
      prepared.add(program);
      pending.delete(program);
      if (performance.now() - start >= frameBudgetMs) break;
    }
    if (pending.size) {
      await nextFrame(signal);
    } else {
      if (!refresh || refreshes >= 3) return;
      refreshes++;
      refresh();
      pending = new Set(renderer.info.programs?.filter((program) => !prepared.has(program)));
      if (!pending.size) return;
    }
  }
}
