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

/**
 * Render any 3D subject once on the single shared WebGL studio and return a
 * cached PNG data URL. Queued within a tight frame budget so grids of tiles
 * never block scrolling or input.
 */
export async function renderModel3DStill(
  createSubject: Model3DSubjectFactory,
  options: RenderModel3DStillOptions = {},
): Promise<string | null> {
  const width = options.width ?? 220;
  const height = options.height ?? 220;
  const lighting = options.lighting ?? "studio";
  const cacheKey = options.cacheKey;

  if (cacheKey) {
    const cached = sharedWebGLStudio.getCachedStill(cacheKey);
    if (cached) return cached;
  }

  const renderer = sharedWebGLStudio.getRenderer();
  if (!renderer) return null;

  const signal = options.signal;
  if (signal?.aborted) return null;

  const renderBuilt = (
    subject: Awaited<ReturnType<Model3DSubjectFactory>>,
  ): string | null => {
    try {
      if (signal?.aborted) return null;
      if (cacheKey) {
        const hit = sharedWebGLStudio.getCachedStill(cacheKey);
        if (hit) return hit;
      }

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

      renderer.setPixelRatio(1);
      renderer.setSize(width, height, false);
      renderer.toneMappingExposure =
        options.exposure ?? subject.exposure ?? 1.08;
      renderer.render(scene, camera);

      const dataUrl = renderer.domElement.toDataURL("image/png");
      if (cacheKey && dataUrl) {
        sharedWebGLStudio.setCachedStill(cacheKey, dataUrl);
      }
      return dataUrl || null;
    } catch {
      return null;
    } finally {
      subject.dispose();
    }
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
      try {
        const builtOrPromise = createSubject(renderer);
        if (builtOrPromise instanceof Promise) {
          void builtOrPromise.then(
            (subject) => finish(renderBuilt(subject)),
            () => finish(null),
          );
        } else {
          finish(renderBuilt(builtOrPromise));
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
