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

  const scene = new THREE.Scene();
  const room = new THREE.Mesh(
    new THREE.BoxGeometry(30, 30, 30),
    new THREE.MeshBasicMaterial({ color: 0x090c12, side: THREE.BackSide }),
  );
  scene.add(room);
  const panel = (
    width: number,
    height: number,
    position: [number, number, number],
    color: number,
    intensity: number,
  ): void => {
    const mesh = new THREE.Mesh(
      new THREE.PlaneGeometry(width, height),
      new THREE.MeshBasicMaterial({
        color: new THREE.Color(color).multiplyScalar(intensity),
        side: THREE.DoubleSide,
      }),
    );
    mesh.position.set(...position);
    mesh.lookAt(0, 0, 0);
    scene.add(mesh);
  };
  panel(9, 3.2, [-3.8, 6.5, 7], 0xfff1dc, 5.2);
  panel(1.2, 14, [9, 0.5, 3], 0xd6e6ff, 3.4);
  panel(1.1, 14, [-9, -0.5, 1], 0xffd9a6, 2.8);
  panel(12, 1.6, [0, 8, -7], 0xffffff, 4.6);
  panel(11, 4.5, [0, 2.4, 11], 0xfff4e6, 1.5);
  panel(7, 3, [0, -3.5, 11], 0xb8c4d8, 0.7);
  panel(20, 20, [0, -11, 0], 0x1d1712, 0.85);
  const pmrem = new THREE.PMREMGenerator(renderer);
  const target = pmrem.fromScene(scene, 0.04);
  pmrem.dispose();
  scene.traverse((object) => {
    if (object instanceof THREE.Mesh) {
      object.geometry.dispose();
      (object.material as THREE.Material).dispose();
    }
  });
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
  scene.add(new THREE.HemisphereLight(0xdce8ff, 0x1e222c, 0.52));
  const key = new THREE.DirectionalLight(0xfff1dc, 1.65);
  key.position.set(-2.6, 3.8, 5.2);
  scene.add(key);
  const fill = new THREE.DirectionalLight(0x8cb8ff, 0.95);
  fill.position.set(4.5, 1.6, 3.8);
  scene.add(fill);
  const rim = new THREE.DirectionalLight(0xf6d5a3, 1.25);
  rim.position.set(0.2, 3.6, -4.5);
  scene.add(rim);
  return environment;
}
