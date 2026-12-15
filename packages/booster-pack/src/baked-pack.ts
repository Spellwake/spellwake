import { dress, disposeDie, type Stock } from "./imprint";
import { defaultCount, loadPrintFonts, paintFilm } from "./wrapper";
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { PACK, type PackThickness } from "./pack-geometry";
import { inferPackTier, type PackPrint, type PackTier } from "./pack-print";

/**
 * Baked 3D Booster Pack (`booster_openable.glb`) loader, dynamic 2K Scryfall
 * runtime atlas skinner (front U: 0..0.5, back U: 0.5..1.0), and physical
 * left-to-right foil tear + silver-lined mouth flare controller.
 */

export const BAKED_PACK_MODEL_URL = "/models/sealed/booster_openable.glb";
export const BAKED_PACK_NORMAL_URL = "/models/sealed/booster_normal_baked.png";
export const BAKED_PACK_AO_URL = "/models/sealed/booster_ao_baked.png";

/** Native width of `booster_openable.glb` in meters before normalizing to `PACK`. */
const NATIVE_PACK_W = 0.068;
const NORMALIZE_SCALE = PACK.width / NATIVE_PACK_W;
const TEAR_Y_LOCAL = 0.0467;

const THICKNESS_Z_SCALE: Record<PackThickness, number> = {
  slim: 0.72,
  standard: 1.0,
  thick: 1.48,
};

type CachedPackTemplates = {
  bodyGeometry: THREE.BufferGeometry;
  capGeometry: THREE.BufferGeometry;
  normalMap: THREE.Texture | null;
  aoMap: THREE.Texture | null;
};

let templatePromise: Promise<CachedPackTemplates> | null = null;

import { resolveAssetUrl, printEdition } from "./editions";
const grains = new Map<Stock, Promise<THREE.Texture>>();
export function loadGrain(stock: Stock) {
  let job = grains.get(stock);
  if (!job) {
    job = loadMap(
      new THREE.TextureLoader(),
      resolveAssetUrl(
        "/models/sealed/" + (stock === "foil" ? "foil_grain" : stock) + ".png",
      ),
    )
      .then((t) => {
        if (stock !== "foil") {
          t.wrapS = t.wrapT = THREE.RepeatWrapping;
        }
        return t;
      })
      .catch((error) => {
        grains.delete(stock);
        throw error;
      });
    grains.set(stock, job);
  }
  return job;
}
async function loadMap(loader: THREE.TextureLoader, url: string) {
  const tex = await loader.loadAsync(url);
  tex.flipY = false;
  tex.colorSpace = THREE.NoColorSpace;
  tex.anisotropy = 8;
  tex.needsUpdate = true;
  return tex;
}
/** Load and cache the shared `booster_openable.glb` geometries + baked 2K normal/AO maps. */
export function loadBakedPackTemplates(): Promise<CachedPackTemplates> {
  if (templatePromise) return templatePromise;
  templatePromise = (async () => {
    const gltfLoader = new GLTFLoader();
    const texLoader = new THREE.TextureLoader();

    const [gltf, normalMap, aoMap] = await Promise.all([
      gltfLoader.loadAsync(resolveAssetUrl(BAKED_PACK_MODEL_URL)),
      loadMap(texLoader, resolveAssetUrl(BAKED_PACK_NORMAL_URL)),
      loadMap(texLoader, resolveAssetUrl(BAKED_PACK_AO_URL)),
    ]);

    let bodyGeo: THREE.BufferGeometry | null = null;
    let capGeo: THREE.BufferGeometry | null = null;

    gltf.scene.updateMatrixWorld(true);
    gltf.scene.traverse((node) => {
      if (!(node instanceof THREE.Mesh)) return;
      const lower = node.name.toLowerCase();
      if (lower.includes("tearcap") || lower.includes("cap")) {
        capGeo = node.geometry.clone();
      } else if (lower.includes("body")) {
        bodyGeo = node.geometry.clone();
      }
    });

    if (!bodyGeo || !capGeo) {
      throw new Error(
        "booster_openable.glb missing expected Body / TearCap meshes.",
      );
    }

    // Center the native meshes around Y=0 (GLB nodes sit at translation Y=+0.068)
    // and scale uniformly to Spellwake's canonical PACK units (1.0 x 1.794).
    const body = bodyGeo as THREE.BufferGeometry;
    const cap = capGeo as THREE.BufferGeometry;
    body.scale(NORMALIZE_SCALE, NORMALIZE_SCALE, NORMALIZE_SCALE);
    cap.scale(NORMALIZE_SCALE, NORMALIZE_SCALE, NORMALIZE_SCALE);
    // Shift cap geometry so its local origin sits directly on the tear seam for clean pivoting.
    const tearWorldY = TEAR_Y_LOCAL * NORMALIZE_SCALE;
    cap.translate(0, -tearWorldY, 0);

    // Verify TearCap front (+Z) winding matches Body so outer foil faces gl_FrontFacing=true.
    const ensureOutwardWinding = (geo: THREE.BufferGeometry): void => {
      const pos = geo.getAttribute("position");
      const norm = geo.getAttribute("normal");
      if (!pos || !norm) return;
      let dotSum = 0;
      for (let i = 0; i < pos.count; i += 1) {
        const z = pos.getZ(i);
        if (Math.abs(z) > 0.002) {
          dotSum += Math.sign(z) * norm.getZ(i);
        }
      }
      if (dotSum < 0) {
        const idx = geo.getIndex();
        if (idx) {
          for (let i = 0; i < idx.count; i += 3) {
            const b = idx.getX(i + 1);
            const c = idx.getX(i + 2);
            idx.setX(i + 1, c);
            idx.setX(i + 2, b);
          }
          idx.needsUpdate = true;
        }
        geo.computeVertexNormals();
      }
    };
    ensureOutwardWinding(body);
    ensureOutwardWinding(cap);

    // Ensure AO map reads UV0 (Three.js r151+ supports channel 0 directly).
    if (aoMap) {
      aoMap.channel = 0;
    }

    return { bodyGeometry: body, capGeometry: cap, normalMap, aoMap };
  })().catch((err) => {
    templatePromise = null;
    throw err;
  });
  return templatePromise;
}

const SVG_RASTER_MAX = 512;

function isSvgBlob(blob: Blob, url: string): boolean {
  if (blob.type.toLowerCase().includes("svg")) return true;
  return /\.svg(?:[?#]|$)/i.test(url);
}

async function fetchImageBitmapCors(
  url: string | null | undefined,
  signal?: AbortSignal,
): Promise<ImageBitmap | HTMLImageElement | null> {
  if (!url) return null;
  try {
    const res = await fetch(url, {
      mode: "cors",
      credentials: "omit",
      ...(signal ? { signal } : {}),
    });
    if (!res.ok) return null;
    const blob = await res.blob();
    const svg = isSvgBlob(blob, url);
    if (!svg && typeof createImageBitmap === "function") {
      try {
        return await createImageBitmap(blob);
      } catch {
        // Fall through to <img> decoding.
      }
    }
    const objectUrl = URL.createObjectURL(blob);
    try {
      const img = await new Promise<HTMLImageElement | null>((resolve) => {
        const el = new Image();
        el.onload = () => resolve(el);
        el.onerror = () => resolve(null);
        el.src = objectUrl;
      });
      if (!img) return null;
      if (typeof img.decode === "function") {
        await img.decode().catch(() => undefined);
      }
      const nw = img.naturalWidth || img.width;
      const nh = img.naturalHeight || img.height;
      if (
        svg &&
        nw > 0 &&
        nh > 0 &&
        typeof document !== "undefined" &&
        typeof createImageBitmap === "function"
      ) {
        const scale = SVG_RASTER_MAX / Math.max(nw, nh);
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(1, Math.round(nw * scale));
        canvas.height = Math.max(1, Math.round(nh * scale));
        const ctx = canvas.getContext("2d");
        if (ctx) {
          ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
          try {
            return await createImageBitmap(canvas);
          } catch {
            // Fall back to decoded <img>.
          }
        }
      }
      return img;
    } finally {
      URL.revokeObjectURL(objectUrl);
    }
  } catch {
    return null;
  }
}

export type BakedPackAtlasMaps = {
  albedo: THREE.CanvasTexture;
  /** G = roughness, B = metalness, R = iridescence mask (Three.js channel layout). */
  finish: THREE.CanvasTexture;
  tier: PackTier;
  dispose: () => void;
};

/**
 * Dynamically composite the 2D UV atlas (`Front U: 0..0.5`, `Back U: 0.5..1.0`)
 * for `booster_openable.glb` directly from Scryfall key art + official set SVG,
 */
export async function buildBakedPackMaps(
  print: PackPrint,
  options: {
    anisotropy?: number;
    resolution?: 512 | 1024 | 2048;
    signal?: AbortSignal;
  } = {},
): Promise<BakedPackAtlasMaps> {
  const tier = print.tier ?? inferPackTier(print.kind);
  const edition = print.setCode
    ? await printEdition(0, print.setCode, print.kind, tier)
    : undefined;
  if (edition)
    print = {
      ...print,
      kind:
        tier === "vintage"
          ? "Vintage Booster"
          : edition.sku.label.replace(/ Pack$/, ""),
      ...(edition.sku.cardCount && !print.cardCountText
        ? { cardCountText: `${edition.sku.cardCount} cards` }
        : {}),
      setName: edition.title,
      artUrl: edition.art,
      symbolUrl: edition.icon,
    };
  const W = options.resolution ?? 1024;
  const H = W;
  const HALF = W / 2;
  const seal = Math.round(H * 0.085);
  const [artImg, symbolImg] = await Promise.all([
    fetchImageBitmapCors(print.artUrl ?? null, options.signal),
    fetchImageBitmapCors(print.symbolUrl, options.signal),
    loadPrintFonts(),
  ]);
  const makeCanvas = (): [HTMLCanvasElement, CanvasRenderingContext2D] => {
    const c = document.createElement("canvas");
    c.width = W;
    c.height = H;
    const ctx = c.getContext("2d");
    if (!ctx) throw new Error("2D canvas required for booster pack textures.");
    return [c, ctx];
  };

  const [albedoCanvas, aCtx] = makeCanvas();
  const [finishCanvas, fCtx] = makeCanvas();
  paintFilm(
    aCtx,
    fCtx,
    artImg,
    symbolImg,
    {
      ...print,
      tier,
      cardCountText: print.cardCountText ?? defaultCount(tier),
    },
    HALF,
    seal,
  );
  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();

  const anisotropy = options.anisotropy ?? 4;
  const albedo = new THREE.CanvasTexture(albedoCanvas);
  albedo.flipY = false;
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = anisotropy;
  albedo.needsUpdate = true;

  const finish = new THREE.CanvasTexture(finishCanvas);
  finish.flipY = false;
  finish.colorSpace = THREE.NoColorSpace;
  finish.anisotropy = anisotropy;
  finish.needsUpdate = true;

  return {
    albedo,
    finish,
    tier,
    dispose() {
      albedo.dispose();
      finish.dispose();
      disposeDie(albedo);
    },
  };
}

/**
 * Create the two-sided metallic foil material for `booster_openable.glb`:
 * - Outer face (`gl_FrontFacing`): Scryfall albedo + baked normal/AO + registered die + foil sheen.
 * - Inner face (`!gl_FrontFacing`): shiny silver-aluminum Mylar lining visible when the pouch rips open!
 */
export function createBakedPackFoilMaterial(
  maps: BakedPackAtlasMaps,
  sharedNormal: THREE.Texture | null,
  sharedAo: THREE.Texture | null,
): THREE.MeshPhysicalMaterial {
  const isCollector = maps.tier === "collector";
  const mat = new THREE.MeshPhysicalMaterial({
    map: maps.albedo,
    ...(sharedNormal
      ? { normalMap: sharedNormal, normalScale: new THREE.Vector2(0.85, 0.85) }
      : {}),
    ...(sharedAo ? { aoMap: sharedAo, aoMapIntensity: 0.35 } : {}),
    roughnessMap: maps.finish,
    metalnessMap: maps.finish,
    iridescenceMap: maps.finish,
    roughness: 1,
    metalness: 1,
    iridescence: isCollector ? 0.88 : 0.42,
    iridescenceIOR: 1.38,
    iridescenceThicknessRange: [180, 620],
    clearcoat: isCollector ? 0.56 : 0.38,
    clearcoatRoughness: 0.16,
    envMapIntensity: 1.15,
    side: THREE.DoubleSide,
  });

  mat.onBeforeCompile = (shader) => {
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <map_fragment>",
        `#include <map_fragment>
        if (!gl_FrontFacing) {
          diffuseColor.rgb = vec3(0.78, 0.80, 0.84);
        }`,
      )
      .replace(
        "#include <roughnessmap_fragment>",
        `#include <roughnessmap_fragment>
        if (!gl_FrontFacing) {
          roughnessFactor = 0.22;
        }`,
      )
      .replace(
        "#include <metalnessmap_fragment>",
        `#include <metalnessmap_fragment>
        if (!gl_FrontFacing) {
          metalnessFactor = 0.96;
        }`,
      );
  };
  mat.customProgramCacheKey = () => `baked-pack-foil-${maps.tier}`;
  return mat;
}

export type BakedPackInstance = {
  readonly group: THREE.Group;
  readonly bodyMesh: THREE.Mesh;
  readonly capGroup: THREE.Group;
  readonly capMesh: THREE.Mesh;
  readonly tearY: number;
  /** Physical progressive left-to-right tear (`0` = sealed, `1` = ripped off & mouth flared). */
  setOpenProgress(progress: number): void;
  setContactProgress(progress: number): void;
  dispose(): void;
};

/**
 * Instantiate one baked openable booster pack normalized to `PACK.width x PACK.height`,
 * dynamically skinned with `print` and backed by the shared `booster_openable.glb` + 2K maps.
 */
export async function createBakedPackInstance(
  print: PackPrint,
  options: {
    thickness?: PackThickness;
    anisotropy?: number;
    resolution?: 512 | 1024 | 2048;
    signal?: AbortSignal;
  } = {},
): Promise<BakedPackInstance> {
  const [templates, maps, grain] = await Promise.all([
    loadBakedPackTemplates(),
    buildBakedPackMaps(print, {
      ...(options.anisotropy !== undefined
        ? { anisotropy: options.anisotropy }
        : {}),
      ...(options.resolution !== undefined
        ? { resolution: options.resolution }
        : {}),
      ...(options.signal ? { signal: options.signal } : {}),
    }),
    loadGrain("foil"),
  ]);
  const contact = { value: 0 };
  const raw = createBakedPackFoilMaterial(
    maps,
    templates.normalMap,
    templates.aoMap,
  );
  const material = dress(raw, "foil", grain, contact);
  raw.dispose();
  const tearY = TEAR_Y_LOCAL * NORMALIZE_SCALE;
  const zScale = THICKNESS_Z_SCALE[options.thickness ?? "standard"];

  const group = new THREE.Group();
  group.name = "baked-booster-pack";

  const bodyMesh = new THREE.Mesh(templates.bodyGeometry, material);
  bodyMesh.name = "Openable_Body";
  bodyMesh.scale.z = zScale;
  group.add(bodyMesh);

  const capGroup = new THREE.Group();
  capGroup.name = "Openable_TearCap_Pivot";
  capGroup.position.set(0, tearY, 0);
  const capMesh = new THREE.Mesh(templates.capGeometry, material);
  capMesh.name = "Openable_TearCap";
  capMesh.scale.z = zScale;
  capGroup.add(capMesh);
  group.add(capGroup);

  const setOpenProgress = (progress: number): void => {
    const t = Number.isFinite(progress)
      ? Math.max(0, Math.min(1, progress))
      : 0;
    contact.value = t;
    // Progressive left-to-right tear: cap peels upward-right and lifts clear of the mouth
    const peel = Math.min(1, t / 0.65);
    const flight = Math.max(0, (t - 0.55) / 0.45);
    capGroup.position.set(
      peel * 0.22 + flight * 0.55,
      tearY + peel * 0.14 + flight * 0.34,
      peel * 0.08 + flight * 0.22,
    );
    capGroup.rotation.set(
      -peel * 0.24 - flight * 0.32,
      peel * 0.14,
      -peel * 0.36 - flight * 0.28,
    );
    // Subtle mouth flare in Z as the top unseals so cards glide straight up with zero clipping.
    bodyMesh.scale.z = zScale * (1 + peel * 0.28);
  };

  return {
    group,
    bodyMesh,
    capGroup,
    capMesh,
    tearY,
    setOpenProgress,
    setContactProgress(t) {
      contact.value = t;
    },
    dispose() {
      material.dispose();
      maps.dispose();
    },
  };
}
