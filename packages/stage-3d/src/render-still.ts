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

  const subject = await createSubject(renderer);

  return new Promise<string | null>((resolve) => {
    sharedWebGLStudio.enqueueStill(() => {
      try {
        if (cacheKey) {
          const hit = sharedWebGLStudio.getCachedStill(cacheKey);
          if (hit) {
            subject.dispose();
            resolve(hit);
            return;
          }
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
        resolve(dataUrl);
      } catch {
        resolve(null);
      } finally {
        subject.dispose();
      }
    }, options.prioritize ?? false);
  });
}
