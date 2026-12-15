import * as THREE from "three";

export type SleeveFilmKind = "matte" | "gloss";
export type SleeveFilm = {
  kind: SleeveFilmKind;
  normal: THREE.Texture;
  surface: THREE.Texture;
};

export function sleeveFilmPaths(kind: SleeveFilmKind) {
  return [
    `materials/sleeves/film/${kind}-normal.webp`,
    `materials/sleeves/film/${kind}-surface.webp`,
  ] as const;
}

// One sheet, with the opening at the top and compressed edges on three sides.
// The red and green channels of the second map hold occlusion and roughness.
export function loadSleeveFilm(
  kind: SleeveFilmKind,
  load: (url: string) => THREE.Texture,
): SleeveFilm {
  const base =
    (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ?? "/";
  const [normalPath, surfacePath] = sleeveFilmPaths(kind);
  const normal = load(base + normalPath);
  const surface = load(base + surfacePath);
  for (const texture of [normal, surface]) {
    texture.colorSpace = THREE.NoColorSpace;
    texture.flipY = true;
    texture.anisotropy = 8;
  }
  return { kind, normal, surface };
}

// The shared studio renders many tiles with the same two sheets. Wait for both
// maps before capturing any tile, including concurrent requests for one finish.
const studioFilms = new Map<SleeveFilmKind, { film: SleeveFilm; ready: Promise<void> }>();

export function studioSleeveFilm(kind: SleeveFilmKind) {
  const cached = studioFilms.get(kind);
  if (cached) return cached;
  const manager = new THREE.LoadingManager();
  const ready = new Promise<void>((resolve, reject) => {
    manager.onLoad = resolve;
    manager.onError = (url) => {
      studioFilms.delete(kind);
      reject(new Error(url));
    };
  });
  const loader = new THREE.TextureLoader(manager);
  const film = loadSleeveFilm(kind, (url) => loader.load(url));
  const entry = { film, ready };
  studioFilms.set(kind, entry);
  return entry;
}

export function applySleeveFilm(material: THREE.MeshPhysicalMaterial, film: SleeveFilm) {
  const matte = film.kind === "matte";
  material.normalMap = film.normal;
  // Gloss slopes are encoded at 4x to keep small changes above 8-bit quantization.
  material.normalScale.setScalar(matte ? 1.18 : 0.25);
  material.roughnessMap = material.aoMap = film.surface;
  material.roughness = matte ? 0.92 : 1.24;
  material.aoMapIntensity = matte ? 1 : 0.62;
  material.ior = matte ? 1.5 : 1.52;
  material.specularIntensity = matte ? 0.91 : 0.78;
  material.envMapIntensity = matte ? 1.05 : 1.1;
  material.clearcoat = matte ? 0 : 0.72;
  material.clearcoatNormalMap = matte ? null : film.normal;
  material.clearcoatNormalScale.setScalar(0.25);
  material.clearcoatRoughnessMap = matte ? null : film.surface;
  material.clearcoatRoughness = 0.8;
}
