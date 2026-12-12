import * as THREE from "three";
import {
  autoFrameCamera,
  createStudioLights,
  sharedWebGLStudio,
} from "./studio";
import type {
  Model3DSubjectFactory,
  RenderModel3DStillOptions,
} from "./types";

export function getCachedModel3DStill(cacheKey: string): string | null {
  return sharedWebGLStudio.getCachedStill(cacheKey);
}

export function getCachedModel3DStillBitmap(
  cacheKey: string,
): ImageBitmap | null {
  return sharedWebGLStudio.getCachedStillBitmap(cacheKey);
}

async function compileAndCaptureStill<T>(
  renderer: THREE.WebGLRenderer,
  subject: Awaited<ReturnType<Model3DSubjectFactory>>,
  options: RenderModel3DStillOptions,
  capture: (vp: {
    renderer: THREE.WebGLRenderer;
    pixelW: number;
    pixelH: number;
    srcY: number;
  }) => Promise<T | null> | T | null,
): Promise<T | null> {
  const width = options.width ?? 220;
  const height = options.height ?? 220;
  const lighting = options.lighting ?? "studio";
  const signal = options.signal;
  try {
    if (signal?.aborted || renderer.getContext().isContextLost()) return null;
    const scene = new THREE.Scene();
    const env = sharedWebGLStudio.getEnvironment(lighting);
    if (env) scene.environment = env;

    const lights = subject.lights ?? createStudioLights(lighting);
    for (const light of lights) scene.add(light);
    scene.add(subject.object);

    const camera = new THREE.PerspectiveCamera(
      options.camera?.fov ?? 34,
      width / Math.max(height, 1),
      options.camera?.near ?? 0.1,
      options.camera?.far ?? 80,
    );
    if (subject.configureCamera) {
      subject.configureCamera(camera, width, height);
    } else {
      autoFrameCamera(camera, subject.object, options.camera);
    }

    // Compile shaders off-thread via KHR_parallel_shader_compile before the first draw
    // so cold materials never stall the main thread inside getProgramParameter.
    if (typeof renderer.compileAsync === "function") {
      await renderer.compileAsync(scene, camera);
      if (signal?.aborted || renderer.getContext().isContextLost()) return null;
      // Re-enqueue the actual draw+capture on the frame-budgeted still queue so multiple
      // tiles finishing compileAsync simultaneously never burst in a single frame.
      return await new Promise<T | null>((resolve) => {
        let settled = false;
        const done = (val: T | null): void => {
          if (settled) return;
          settled = true;
          signal?.removeEventListener("abort", onAbort);
          resolve(val);
        };
        const cancelDraw = sharedWebGLStudio.enqueueStill(() => {
          if (signal?.aborted) {
            done(null);
            return;
          }
          const vp = sharedWebGLStudio.prepareViewport(width, height);
          if (!vp || vp.renderer.getContext().isContextLost()) {
            done(null);
            return;
          }
          vp.renderer.toneMappingExposure =
            options.exposure ?? subject.exposure ?? 1.08;
          vp.renderer.render(scene, camera);
          void Promise.resolve(capture(vp)).then(done, () => done(null));
        }, true);
        const onAbort = (): void => {
          cancelDraw();
          done(null);
        };
        signal?.addEventListener("abort", onAbort, { once: true });
      });
    }

    const vp = sharedWebGLStudio.prepareViewport(width, height);
    if (!vp || vp.renderer.getContext().isContextLost()) return null;
    vp.renderer.toneMappingExposure =
      options.exposure ?? subject.exposure ?? 1.08;
    vp.renderer.render(scene, camera);

    return await capture(vp);
  } catch {
    return null;
  } finally {
    subject.dispose();
  }
}

/**
 * Render any 3D subject once on the single shared WebGL studio and return a
 * cached GPU-backed ImageBitmap (zero synchronous toDataURL / PNG encode stalls).
 */
export async function renderModel3DStillBitmap(
  createSubject: Model3DSubjectFactory,
  options: RenderModel3DStillOptions = {},
): Promise<ImageBitmap | null> {
  const cacheKey = options.cacheKey;
  if (cacheKey) {
    const cached = sharedWebGLStudio.getCachedStillBitmap(cacheKey);
    if (cached) return cached;
  }

  if (!sharedWebGLStudio.getRenderer()) return null;

  const signal = options.signal;
  if (signal?.aborted) return null;

  const renderBuilt = async (
    renderer: THREE.WebGLRenderer,
    subject: Awaited<ReturnType<Model3DSubjectFactory>>,
  ): Promise<ImageBitmap | null> => {
    if (cacheKey) {
      const hit = sharedWebGLStudio.getCachedStillBitmap(cacheKey);
      if (hit) {
        subject.dispose();
        return hit;
      }
    }
    const bitmap = await compileAndCaptureStill(
      renderer,
      subject,
      options,
      async (vp) => {
        const bmp = await sharedWebGLStudio.captureRegionBitmap(
          vp.pixelW,
          vp.pixelH,
          vp.srcY,
        );
        if (signal?.aborted) {
          bmp.close();
          return null;
        }
        return bmp;
      },
    );
    if (bitmap && cacheKey) {
      return sharedWebGLStudio.setCachedStillBitmap(cacheKey, bitmap);
    }
    return bitmap;
  };

  return new Promise<ImageBitmap | null>((resolve) => {
    let settled = false;
    const finish = (val: ImageBitmap | null): void => {
      if (settled) return;
      settled = true;
      signal?.removeEventListener("abort", onAbort);
      resolve(val);
    };
    const cancelQueued = sharedWebGLStudio.enqueueStill(() => {
      if (signal?.aborted) {
        finish(null);
        return;
      }
      if (cacheKey) {
        const hit = sharedWebGLStudio.getCachedStillBitmap(cacheKey);
        if (hit) {
          finish(hit);
          return;
        }
      }
      const renderer = sharedWebGLStudio.getRenderer();
      if (!renderer || renderer.getContext().isContextLost()) {
        finish(null);
        return;
      }
      try {
        const builtOrPromise = createSubject(renderer);
        if (builtOrPromise instanceof Promise) {
          void builtOrPromise.then(
            (subject) =>
              void renderBuilt(renderer, subject).then(finish, () => finish(null)),
            () => finish(null),
          );
        } else {
          void renderBuilt(renderer, builtOrPromise).then(finish, () =>
            finish(null),
          );
        }
      } catch {
        finish(null);
      }
    }, options.prioritize ?? false);

    const onAbort = (): void => {
      cancelQueued();
      finish(null);
    };
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

/**
 * Render any 3D subject once on the single shared WebGL studio and return a
 * cached PNG data URL. Queued within a tight frame budget so grids of tiles
 * never block scrolling or input.
 */
export async function renderModel3DStill(
  createSubject: Model3DSubjectFactory,
  options: RenderModel3DStillOptions = {},
): Promise<string | null> {
  const cacheKey = options.cacheKey;

  if (cacheKey) {
    const cached = sharedWebGLStudio.getCachedStill(cacheKey);
    if (cached) return cached;
  }

  if (!sharedWebGLStudio.getRenderer()) return null;

  const signal = options.signal;
  if (signal?.aborted) return null;

  const renderBuilt = async (
    renderer: THREE.WebGLRenderer,
    subject: Awaited<ReturnType<Model3DSubjectFactory>>,
  ): Promise<string | null> => {
    if (cacheKey) {
      const hit = sharedWebGLStudio.getCachedStill(cacheKey);
      if (hit) {
        subject.dispose();
        return hit;
      }
    }
    const dataUrl = await compileAndCaptureStill(
      renderer,
      subject,
      options,
      (vp) =>
        sharedWebGLStudio.captureRegionDataUrl(
          vp.pixelW,
          vp.pixelH,
          vp.srcY,
          "image/png",
        ),
    );
    if (cacheKey && dataUrl) {
      sharedWebGLStudio.setCachedStill(cacheKey, dataUrl);
    }
    return dataUrl || null;
  };

  return new Promise<string | null>((resolve) => {
    let settled = false;
    const finish = (val: string | null): void => {
      if (settled) return;
      settled = true;
      signal?.removeEventListener("abort", onAbort);
      resolve(val);
    };
    const cancelQueued = sharedWebGLStudio.enqueueStill(() => {
      if (signal?.aborted) {
        finish(null);
        return;
      }
      if (cacheKey) {
        const hit = sharedWebGLStudio.getCachedStill(cacheKey);
        if (hit) {
          finish(hit);
          return;
        }
      }
      const renderer = sharedWebGLStudio.getRenderer();
      if (!renderer || renderer.getContext().isContextLost()) {
        finish(null);
        return;
      }
      try {
        const builtOrPromise = createSubject(renderer);
        if (builtOrPromise instanceof Promise) {
          void builtOrPromise.then(
            (subject) =>
              void renderBuilt(renderer, subject).then(finish, () => finish(null)),
            () => finish(null),
          );
        } else {
          void renderBuilt(renderer, builtOrPromise).then(finish, () =>
            finish(null),
          );
        }
      } catch {
        finish(null);
      }
    }, options.prioritize ?? false);

    const onAbort = (): void => {
      cancelQueued();
      finish(null);
    };
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}
