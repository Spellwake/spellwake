import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import * as THREE from "three";

/**
 * Shared dark studio environment and lighting rig for baked booster packs and
 * sealed products, so a pack on the shelf and a pack being opened share the
 * exact same reflections.
 */

/** Parse "#rrggbb" or "#rrggbbaa" into a colour and its alpha. */
export function colour(hex: string): { color: THREE.Color; alpha: number } {
  const value = hex.replace("#", "");
  const color = new THREE.Color(`#${value.slice(0, 6)}`);
  const alpha = value.length >= 8 ? parseInt(value.slice(6, 8), 16) / 255 : 1;
  return { color, alpha };
}

const studioEnvCache = new WeakMap<THREE.WebGLRenderer, THREE.Texture>();
const contextBoundRenderers = new WeakSet<THREE.WebGLRenderer>();

/**
 * Balanced dark studio with softboxes calibrated for full-bleed printed foil
 * (crisp metallic sheen with zero white washout). Cached per WebGLRenderer so
 * PMREM cubemap generation runs once per WebGL context instead of per mount.
 */
function studio(renderer: THREE.WebGLRenderer): THREE.Texture {
  const cached = studioEnvCache.get(renderer);
  if (cached) return cached;

  const scene = new RoomEnvironment();
  const pmrem = new THREE.PMREMGenerator(renderer);
  const target = pmrem.fromScene(scene, 0.044);
  pmrem.dispose();
  scene.dispose();
  if (!renderer.getContext().isContextLost()) {
    studioEnvCache.set(renderer, target.texture);
    if (!contextBoundRenderers.has(renderer)) {
      contextBoundRenderers.add(renderer);
      renderer.domElement.addEventListener("webglcontextlost", () => {
        studioEnvCache.delete(renderer);
      });
    }
  }
  return target.texture;
}

/**
 * Returns the cached PMREM dark studio environment texture for `renderer`
 * without adding lights to a scene (useful on WebGL context restore).
 */
export function studioEnvironment(
  renderer: THREE.WebGLRenderer,
): THREE.Texture {
  return studio(renderer);
}

/**
 * Light a scene with the shared studio environment and its key, rim, and fill lights.
 * The returned environment texture is cached per renderer and must not be disposed by callers.
 */
export function light(
  scene: THREE.Scene,
  renderer: THREE.WebGLRenderer,
): THREE.Texture {
  const environment = studio(renderer);
  scene.environment = environment;
  scene.environmentIntensity = 0.69;
  scene.add(new THREE.HemisphereLight(0xe4efff, 0x978374, 0.64));
  const key = new THREE.DirectionalLight(0xffe9cd, 2.65);
  key.position.set(-0.68, 0.57, 0.73);
  const rim = new THREE.DirectionalLight(0xc0daff, 2.28);
  rim.position.set(3, 3, -2);
  scene.add(key, rim);
  return environment;
}
