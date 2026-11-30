import * as THREE from "three";

/** Track underlying PMREM render targets so disposing the returned texture also frees its FBO. */
const pmremTargets = new WeakMap<THREE.Texture, THREE.WebGLRenderTarget>();

/**
 * Jewelry-grade PMREM softbox HDR studio environment & lighting for 3D portrait seals.
 * Includes broad warm/cool wrap-around studio bounce cards so high-metalness 24k Gold,
 * Benefactor, Silver, Pewter, and Archmage reflect continuous metallic gradients.
 */
export function createEmblemStudioEnvironment(
  renderer: THREE.WebGLRenderer,
): THREE.Texture {
  const envScene = new THREE.Scene();
  const room = new THREE.Mesh(
    new THREE.BoxGeometry(28, 28, 28),
    new THREE.MeshBasicMaterial({ color: 0x222938, side: THREE.BackSide }),
  );
  envScene.add(room);

  const addSoftbox = (
    w: number,
    h: number,
    pos: [number, number, number],
    hex: number,
    intensity: number,
  ) => {
    const mesh = new THREE.Mesh(
      new THREE.PlaneGeometry(w, h),
      new THREE.MeshBasicMaterial({
        color: new THREE.Color(hex).multiplyScalar(intensity),
        side: THREE.DoubleSide,
      }),
    );
    mesh.position.set(pos[0], pos[1], pos[2]);
    mesh.lookAt(0, 0, 0);
    envScene.add(mesh);
  };

  // Primary overhead key softbox + crisp side specular strips
  addSoftbox(11, 4.2, [-3.4, 7.2, 6.8], 0xfff5e4, 5.4);
  addSoftbox(2.2, 14, [8.8, 0.8, 3.4], 0xdcecff, 3.8);
  addSoftbox(2.2, 14, [-8.8, -0.4, 2.2], 0xffdfa8, 3.6);
  addSoftbox(12, 2.4, [0, 7.5, -7.2], 0xffffff, 4.8);
  // Broad wrap-around fill panels eliminating dark shadow bands on curved metallic bezels
  addSoftbox(12, 6.5, [0, 1.4, 10.6], 0xf8f0e2, 2.0);
  addSoftbox(9, 7, [7.2, -2.5, 7.6], 0xe8d9be, 1.45);
  addSoftbox(9, 7, [-7.2, -2.5, 7.6], 0xd2e0f5, 1.35);
  addSoftbox(10, 4.5, [0, -5.2, 8.8], 0xc9beae, 1.2);
  addSoftbox(22, 22, [0, -10.5, 0], 0x3b3228, 1.15);

  const pmrem = new THREE.PMREMGenerator(renderer);
  const rt = pmrem.fromScene(envScene, 0.038);
  pmrem.dispose();
  envScene.traverse((obj) => {
    if (obj instanceof THREE.Mesh) {
      obj.geometry.dispose();
      (obj.material as THREE.Material).dispose();
    }
  });

  const tex = rt.texture;
  pmremTargets.set(tex, rt);
  const origDispose = tex.dispose.bind(tex);
  tex.dispose = () => {
    const target = pmremTargets.get(tex);
    if (target) {
      pmremTargets.delete(tex);
      target.dispose();
    }
    origDispose();
  };
  return tex;
}

/** Configure scene directional lights + optional PMREM studio environment. */
export function configureEmblemStudioLights(
  scene: THREE.Scene,
  renderer?: THREE.WebGLRenderer,
): THREE.Texture | null {
  const env = renderer ? createEmblemStudioEnvironment(renderer) : null;
  if (env) scene.environment = env;

  const hemi = new THREE.HemisphereLight(0xe4eeff, 0x1e1b26, 0.72);
  scene.add(hemi);

  const key = new THREE.DirectionalLight(0xfff4e0, 2.15);
  key.position.set(-2.6, 3.6, 5.2);
  scene.add(key);

  const fill = new THREE.DirectionalLight(0x8ec0ff, 1.1);
  fill.position.set(4.2, 1.2, 3.6);
  scene.add(fill);

  const rim = new THREE.DirectionalLight(0xffcf94, 1.5);
  rim.position.set(0.3, 3.2, -4.4);
  scene.add(rim);

  return env;
}
