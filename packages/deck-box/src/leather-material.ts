import * as THREE from "three";
import { leatherGrain, wearPattern } from "./leather-finish";

/** UV1 measures the hide in model units, independently of the UV0 print. */
export const LEATHER_TILES_PER_UNIT = 2;

/** Put the next cold material job after a paint, without queuing work per box every frame. */
export function yieldForPaint(): Promise<void> {
  return new Promise((resolve) => {
    requestAnimationFrame(() => setTimeout(resolve, 0));
  });
}

export type LeatherMaps = {
  grain: CanvasRenderingContext2D;
  normalMap: THREE.Texture;
  roughnessMap: THREE.Texture;
  grainMap: THREE.Texture;
  wearMap: THREE.Texture;
};

/** Decode external artwork without tainting the WebGL canvas. */
export async function boxImage(url: string): Promise<HTMLImageElement> {
  const result = new Image();
  const isLocalBlobOrData = url.startsWith("blob:") || url.startsWith("data:");
  // Card art may come from Scryfall's servers; it must not taint the texture canvas.
  if (!isLocalBlobOrData) {
    result.crossOrigin = "anonymous";
  }
  result.src = url;
  try {
    await result.decode();
  } catch (cause) {
    if (isLocalBlobOrData) {
      throw new Error(
        `Unable to decode local box texture: ${url.slice(0, 32)}`,
        {
          cause,
        },
      );
    }
    console.warn(
      `Retrying box texture via CORS fetch after decode failure: ${url}`,
      cause,
    );
    try {
      const response = await fetch(url, { mode: "cors", credentials: "omit" });
      if (!response.ok) throw new Error(`HTTP ${response.status}`, { cause });
      const blobUrl = URL.createObjectURL(await response.blob());
      try {
        result.removeAttribute("crossorigin");
        result.src = blobUrl;
        await result.decode();
      } finally {
        URL.revokeObjectURL(blobUrl);
      }
    } catch (retryCause) {
      throw new Error(`Unable to decode box texture: ${url}`, {
        cause: retryCause,
      });
    }
  }
  return result;
}

const shared = new Map<string, Promise<LeatherMaps>>();

/** Both cases use the same decoded images, baked grain and GPU textures. */
export function loadLeatherMaps(assetRoot: string): Promise<LeatherMaps> {
  const root = new URL(assetRoot, document.baseURI).href;
  const pending = shared.get(root);
  if (pending) return pending;
  const maps = Promise.all([
    boxImage(new URL("materials/leather-color.jpg", root).href),
    boxImage(new URL("materials/leather-normal.jpg", root).href),
    boxImage(new URL("materials/leather-roughness.jpg", root).href),
  ])
    .then(async ([color, normal, roughness]) => {
      const grain = leatherGrain(color, normal, roughness);
      await yieldForPaint();
      const grainMap = new THREE.CanvasTexture(grain.canvas);
      const normalMap = new THREE.Texture(normal);
      const roughnessMap = new THREE.Texture(roughness);
      const wearMap = new THREE.CanvasTexture(wearPattern());
      for (const texture of [normalMap, roughnessMap, wearMap, grainMap]) {
        texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
        texture.channel = 1;
        texture.anisotropy = 4;
        texture.needsUpdate = true;
      }
      return { grain, normalMap, roughnessMap, wearMap, grainMap };
    })
    .catch((error: unknown) => {
      shared.delete(root);
      throw error;
    });
  shared.set(root, maps);
  return maps;
}

/** Apply before the first draw so the shader always has the UV1 channel. */
export function setLeatherSurface(
  material: THREE.MeshStandardMaterial,
  maps: LeatherMaps,
  lining = false,
): void {
  material.normalMap = maps.normalMap;
  material.normalScale.setScalar(lining ? 0.44 : 0.32);
  material.roughnessMap = maps.roughnessMap;
  material.roughness = lining ? 0.95 : 0.9;
  material.metalness = 0.04;
}

/**
 * The mesh supplies edge distances and any print or tooling masks. Wear
 * changes both the dye and the reflected light at the same point on the hide.
 */
export function addLeatherShader(
  shader: THREE.WebGLProgramParametersWithUniforms,
  maps: LeatherMaps,
): void {
  shader.uniforms.wearMap = { value: maps.wearMap };
  shader.uniforms.grainMap = { value: maps.grainMap };
  shader.vertexShader =
    "varying vec2 vWearUv;\n" +
    shader.vertexShader.replace(
      "#include <uv_vertex>",
      "#include <uv_vertex>\nvWearUv = uv1 * 0.4;",
    );
  shader.fragmentShader =
    `
    uniform sampler2D wearMap;
    uniform sampler2D grainMap;
    varying vec2 vWearUv;

    float waxLeather(inout vec3 color, float edge, float corner, float printMask,
                     float detailMask, float inkMask, float strength) {
      float wearMask = clamp((mix(0.26, 0.64, detailMask) + corner * 0.72 + edge * 0.22) * strength, 0.0, 1.0);
      wearMask *= 1.0 - inkMask * 0.88;
      float wearNorm = clamp((texture2D(wearMap, vWearUv).r - 0.22) / 0.42, 0.0, 1.0);
      float wear = mix(0.5, mix(0.12, 0.53, wearNorm), wearMask);
      vec4 swatch = texture2D(grainMap, vWearUv * 1.6);
      // Unprinted Cube panels have dye only. Painted surfaces already
      // include the same neutral grain beneath their artwork.
      #ifndef USE_MAP
        color *= sRGBTransferEOTF(swatch).rgb;
      #endif
      float grain = swatch.r;
      float baseLift = mix(0.76, 0.87, max(printMask, inkMask));
      color *= baseLift * mix(1.0, 0.46 + grain * 0.64, detailMask);
      color *= mix(1.0, 0.80 + 0.20 * (1.0 - edge), detailMask);
      vec3 rubbedTone = min(color * 1.12 + vec3(0.010, 0.007, 0.003), vec3(0.72));
      color = wear <= 0.5
        ? color * mix(0.40, 1.0, wear * 2.0)
        : mix(color, rubbedTone, (wear - 0.5) * 0.26);
      return wear;
    }

    float waxRoughness(float roughness, float wear, float tooling) {
      float finish = roughness * mix(1.0, 0.78, smoothstep(0.45, 0.65, wear));
      return clamp(finish * tooling, 0.28, 0.98);
    }
  ` + shader.fragmentShader;
}
