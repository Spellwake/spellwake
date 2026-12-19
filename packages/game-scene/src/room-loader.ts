import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { DRACOLoader } from "three/addons/loaders/DRACOLoader.js";
import { HDRLoader } from "three/addons/loaders/HDRLoader.js";
import { batchTableProps, fitRoomTable } from "./room-table";
import { mountRoomEffects, type RoomEffects } from "./room-effects";
import { shadeLandscape } from "./room-landscape";
import { lightRoomPerimeter } from "./room-perimeter";
import { addSkylightReflection } from "./table-skylight";
import type { GraphicsProfile, RenderLightingMode } from "./graphics";
import {
  dirnameUrl,
  fetchRoomManifest,
  joinAssetUrl,
  type RoomManifest,
  type SceneResult,
} from "./room-manifest";

type BakedMatRecord = {
  mat: THREE.MeshStandardMaterial;
  lightMap: THREE.Texture | null;
  bakedIntensity: number;
  isEmissive: boolean;
  isGlass: boolean;
};

/** Loaded 3D Cycles Hybrid Lightmap room instance with dynamic chairs and quality control. */
export type LoadedRoomInstance = {
  readonly roomId: string;
  readonly effects: RoomEffects | undefined;
  readonly manifest: RoomManifest;
  readonly root: THREE.Group;
  readonly envTexture: THREE.Texture;
  /** Maps bound by onBeforeCompile, outside ordinary material properties. */
  readonly detailMaps: readonly THREE.Texture[];
  readonly envRotationY: number;
  applySettings(profile: GraphicsProfile, mode: RenderLightingMode): void;
  alignChairsToSeatCount(seatCount: number): void;
  /** Lock each active 3D chair directly behind its corresponding playmat's 3D world center. */
  alignChairsToPlaymats(
    targets: readonly { worldX: number; worldZ: number }[],
  ): void;
  /** Hide ceiling rafters & hanging lamps when viewing from high bird's-eye Overview. */
  setOverheadCutaway(enabled: boolean): void;
  /** Keep world-space detail sampling anchored to the canonical table. */
  setReversed(reversed: boolean): void;
  dispose(): void;
};

/** Options for loading a baked 3D room bundle. */
export type LoadRoomOptions = {
  roomId: string;
  manifestUrl: string;
  loadCandleFlow?: () => Promise<Uint8Array>;
  dracoPath: string;
  texturesBaseUrl?: string | undefined;
  renderer: THREE.WebGLRenderer;
  maxAnisotropy: number;
  signal?: AbortSignal | undefined;
  /** Optional loading progress callback (0..1) for the match loading screen. */
  onProgress?: ((fraction: number) => void) | undefined;
};

/** Yield one animation frame so browser paint & CSS/SVG loaders never freeze between heavy decode steps. */
function yieldFrame(): Promise<void> {
  if (typeof requestAnimationFrame === "undefined") return Promise.resolve();
  return new Promise((resolve) => {
    requestAnimationFrame(() => resolve());
  });
}

function createContactAoTexture(): THREE.CanvasTexture {
  const c = document.createElement("canvas");
  c.width = 128;
  c.height = 128;
  const ctx = c.getContext("2d");
  if (ctx) {
    const g = ctx.createRadialGradient(64, 64, 6, 64, 64, 62);
    g.addColorStop(0, "rgba(0,0,0,0.62)");
    g.addColorStop(0.65, "rgba(0,0,0,0.28)");
    g.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, 128, 128);
  }
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

function normalizeNodeName(name: string): string {
  return name.toLowerCase().replace(/[^a-z0-9]+/g, "");
}

function matchesMaterialList(
  materialName: string,
  candidates: readonly string[],
): boolean {
  return candidates.some(
    (candidate) =>
      materialName === candidate || materialName.startsWith(candidate),
  );
}

/**
 * Load a baked Blender Cycles room pack (Draco+WebP GLB, OIDN HDR lightmap atlases,
 * 360-degree Cycles HDRI probe, live specular-only lights, Hero Trio PBR/POM shaders,
 * and dynamic 2P/4P/6P chairs). Never throws; returns `SceneResult<LoadedRoomInstance>`.
 */
export async function loadBakedRoom(
  options: LoadRoomOptions,
): Promise<SceneResult<LoadedRoomInstance>> {
  if (options.signal?.aborted) {
    return { status: "fail", reason: "Room load aborted" };
  }

  const manifestResult = await fetchRoomManifest(
    options.manifestUrl,
    options.signal,
  );
  if (manifestResult.status === "fail") {
    return manifestResult;
  }
  const manifest = manifestResult.data;
  const roomBaseUrl = dirnameUrl(options.manifestUrl);
  const ownedTextures: THREE.Texture[] = [];
  const ownedMaterials: THREE.Material[] = [];
  const ownedGeometries: THREE.BufferGeometry[] = [];
  let envRenderTarget: THREE.WebGLRenderTarget | null = null;
  let effects: RoomEffects | undefined;
  let glbRoot: THREE.Object3D | null = null;

  const disposePartial = (): void => {
    effects?.dispose();
    for (const tex of ownedTextures) tex.dispose();
    for (const mat of ownedMaterials) mat.dispose();
    for (const geo of ownedGeometries) geo.dispose();
    envRenderTarget?.dispose();
    if (glbRoot) {
      glbRoot.traverse((obj) => {
        if (!(obj instanceof THREE.Mesh)) return;
        if (obj instanceof THREE.BatchedMesh) obj.dispose();
        else obj.geometry.dispose();
        const mats = Array.isArray(obj.material)
          ? obj.material
          : [obj.material];
        for (const m of mats) {
          if (m instanceof THREE.MeshBasicMaterial || m instanceof THREE.MeshStandardMaterial) {
            m.map?.dispose();
            if (m instanceof THREE.MeshBasicMaterial) m.lightMap?.dispose();
            m.aoMap?.dispose();
            m.alphaMap?.dispose();
          }
          if (m instanceof THREE.MeshStandardMaterial) {
            m.normalMap?.dispose();
            m.roughnessMap?.dispose();
            m.metalnessMap?.dispose();
            m.emissiveMap?.dispose();
            m.bumpMap?.dispose();
            m.displacementMap?.dispose();
          }
          if (m instanceof THREE.MeshPhysicalMaterial) {
            m.clearcoatMap?.dispose();
            m.clearcoatNormalMap?.dispose();
            m.clearcoatRoughnessMap?.dispose();
            m.specularColorMap?.dispose();
            m.specularIntensityMap?.dispose();
          }
          m.dispose();
        }
      });
    }
  };

  try {
    const texLoader = new THREE.TextureLoader();
    texLoader.setCrossOrigin("anonymous");
    const hdrLoader = new HDRLoader();
    const maxAniso = Math.max(1, options.maxAnisotropy);

    // Launch all independent network/decode fetches in parallel (lightmap atlases,
    // HDR environment probe, hero detail textures, and Draco+WebP GLB room mesh)
    // so CDN / local asset RTTs overlap instead of stacking sequentially.
    const heroCfg = manifest.hero ?? {
      floorMaterialNames: ["Ground-2"],
      tableMaterialNames: ["Table2-16"],
      chairMaterialNames: ["Table2-17"],
      chairNodePattern: "dinnerchair",
    };
    if ((heroCfg.floorTextureDir || heroCfg.tableTextureDir) && !options.texturesBaseUrl) {
      disposePartial();
      return { status: "fail", reason: "Room detail texture base URL required" };
    }

    const atlasMap = new Map<number, THREE.Texture>();
    const atlasEntries = Object.entries(manifest.atlases);
    let atlasesCompleted = 0;
    let probeDone = false;
    let glbFrac = 0;
    const reportProgress = () => {
      const atlasFrac = atlasesCompleted / Math.max(1, atlasEntries.length);
      options.onProgress?.(
        0.12 + atlasFrac * 0.24 + (probeDone ? 0.16 : 0) + glbFrac * 0.26,
      );
    };

    const atlasesPromise = Promise.all(
      atlasEntries.map(async ([idxStr, filename]) => {
        if (options.signal?.aborted) return;
        const url = joinAssetUrl(roomBaseUrl, filename);
        const isHdr = filename.toLowerCase().endsWith(".hdr");
        await new Promise<void>((resolve, reject) => {
          if (isHdr) {
            hdrLoader.load(
              url,
              (tex) => {
                tex.flipY = false;
                tex.channel = 1;
                tex.colorSpace = THREE.LinearSRGBColorSpace;
                tex.generateMipmaps = false;
                tex.minFilter = THREE.LinearFilter;
                tex.magFilter = THREE.LinearFilter;
                ownedTextures.push(tex);
                atlasMap.set(Number(idxStr), tex);
                resolve();
              },
              undefined,
              reject,
            );
          } else {
            texLoader.load(
              url,
              (tex) => {
                tex.flipY = false;
                tex.channel = 1;
                tex.colorSpace = THREE.SRGBColorSpace;
                tex.anisotropy = maxAniso;
                tex.generateMipmaps = true;
                tex.minFilter = THREE.LinearMipmapLinearFilter;
                tex.magFilter = THREE.LinearFilter;
                ownedTextures.push(tex);
                atlasMap.set(Number(idxStr), tex);
                resolve();
              },
              undefined,
              reject,
            );
          }
        });
        atlasesCompleted += 1;
        reportProgress();
      }),
    );

    const probeUrl = joinAssetUrl(roomBaseUrl, manifest.probeFile);
    const probePromise = hdrLoader.loadAsync(probeUrl).then((probe) => {
      probeDone = true;
      reportProgress();
      return probe;
    });

    const detailLoads: Promise<void>[] = [];
    const imageLoader = new THREE.ImageLoader();
    const loadOptionalDetailSet = (
      dir: string | undefined,
      repX: number,
      repY: number,
    ): {
      diffuse: THREE.Texture;
      normal: THREE.Texture;
      rough: THREE.Texture;
      height: THREE.Texture;
    } | null => {
      if (!dir || !options.texturesBaseUrl) return null;
      const base = joinAssetUrl(options.texturesBaseUrl, dir);
      const loadOne = (file: string, srgb: boolean): THREE.Texture => {
        const tex = new THREE.Texture();
        detailLoads.push(
          imageLoader.loadAsync(joinAssetUrl(base, file)).then((image) => {
            tex.image = image;
            tex.needsUpdate = true;
          }),
        );
        tex.wrapS = THREE.RepeatWrapping;
        tex.wrapT = THREE.RepeatWrapping;
        tex.repeat.set(repX, repY);
        tex.anisotropy = maxAniso;
        tex.colorSpace = srgb ? THREE.SRGBColorSpace : THREE.NoColorSpace;
        ownedTextures.push(tex);
        return tex;
      };
      return {
        diffuse: loadOne("map.jpg", true),
        normal: loadOne("normalMap.jpg", false),
        rough: loadOne("roughnessMap.jpg", false),
        height: loadOne("heightMap.png", false),
      };
    };
    const floorDetail = loadOptionalDetailSet(
      heroCfg.floorTextureDir,
      6.5,
      5.5,
    );
    const tableDetail = loadOptionalDetailSet(heroCfg.tableTextureDir, 1, 1);

    const draco = new DRACOLoader().setDecoderPath(options.dracoPath);
    const manager = new THREE.LoadingManager();
    let dependencyFailed = false;
    manager.onError = () => {
      dependencyFailed = true;
    };
    const gltfLoader = new GLTFLoader(manager).setDRACOLoader(draco);
    const glbUrl = joinAssetUrl(roomBaseUrl, manifest.glbFile);
    const gltfPromise = gltfLoader
      .loadAsync(glbUrl, (evt) => {
        if (evt.lengthComputable && evt.total > 0) {
          glbFrac = Math.min(1, evt.loaded / evt.total);
          reportProgress();
        }
      })
      .finally(() => draco.dispose());

    const [, loadedProbe, , gltf] = await Promise.all([
      atlasesPromise,
      probePromise,
      Promise.all(detailLoads),
      gltfPromise,
    ]);

    if (options.signal?.aborted) {
      loadedProbe.dispose();
      glbRoot = gltf.scene;
      disposePartial();
      return { status: "fail", reason: "Room load aborted" };
    }

    // Compile the HDR environment probe into a PMREM texture, yielding a frame
    // around the GPU pass so the loading screen stays smooth.
    try {
      await yieldFrame();
      if (options.signal?.aborted) {
        glbRoot = gltf.scene;
        disposePartial();
        return { status: "fail", reason: "Room load aborted" };
      }
      const pmrem = new THREE.PMREMGenerator(options.renderer);
      try {
        envRenderTarget = pmrem.fromEquirectangular(loadedProbe);
      } finally {
        pmrem.dispose();
      }
    } finally {
      loadedProbe.dispose();
    }
    const envTexture = envRenderTarget.texture;
    options.onProgress?.(0.78);
    await yieldFrame();

    if (options.signal?.aborted) {
      glbRoot = gltf.scene;
      disposePartial();
      return { status: "fail", reason: "Room load aborted" };
    }

    const model = gltf.scene;
    glbRoot = model;
    if (dependencyFailed) {
      disposePartial();
      return { status: "fail", reason: "Room texture load failed" };
    }

    fitRoomTable(model, manifest);
    shadeLandscape(model, manifest.id);
    lightRoomPerimeter(model, manifest.id);

    // Build normalized lookup for mesh -> lightmap atlas
    const normAtlasLookup = new Map<string, number>();
    for (const [meshName, atlasIdx] of Object.entries(manifest.meshToAtlas)) {
      normAtlasLookup.set(meshName, atlasIdx);
      normAtlasLookup.set(normalizeNodeName(meshName), atlasIdx);
    }

    const bakedUniform = { value: 1.0 };
    const pomScaleUniform = { value: 0.016 };
    const heroDetailUniform = { value: 1.0 };
    const tableDirection = { value: 1.0 };
    const overheadCutUniform = { value: 0.0 };
    const bakedMatRecords: BakedMatRecord[] = [];
    const overheadFixtures: THREE.Object3D[] = [];
    const wiredMats = new Set<THREE.Material>();

    const allMeshes: THREE.Mesh[] = [];
    model.traverse((obj) => {
      const normName = normalizeNodeName(obj.name);
      if (
        normName.includes("ceilinglamp") ||
        normName.includes("pooltablelamp") ||
        normName.includes("chandelier")
      ) {
        overheadFixtures.push(obj);
      }
      if (obj instanceof THREE.Mesh) allMeshes.push(obj);
    });

    if (allMeshes.length === 0) {
      disposePartial();
      return { status: "fail", reason: "Room model contains no meshes" };
    }

    // Track each material's highest Y in room space so we only inject fragment
    // `discard` cutaway on upper geometry, preserving hardware Early-Z on lower meshes.
    const [, roomCy] = manifest.tableCenterThree;
    const roomWorldScale = manifest.worldScale;
    model.updateMatrixWorld(true);
    const matMaxRoomY = new Map<THREE.Material, number>();
    const meshBounds = new THREE.Box3();
    for (const obj of allMeshes) {
      meshBounds.setFromObject(obj);
      if (meshBounds.isEmpty()) continue;
      const maxY = (meshBounds.max.y - roomCy) * roomWorldScale;
      const objMats = Array.isArray(obj.material) ? obj.material : [obj.material];
      for (const mat of objMats) {
        const prev = matMaxRoomY.get(mat);
        if (prev === undefined || maxY > prev) {
          matMaxRoomY.set(mat, maxY);
        }
      }
    }

    for (let meshIdx = 0; meshIdx < allMeshes.length; meshIdx += 1) {
      if (meshIdx > 0 && meshIdx % 14 === 0) {
        options.onProgress?.(0.78 + (meshIdx / allMeshes.length) * 0.1);
        await yieldFrame();
        if (options.signal?.aborted) {
          disposePartial();
          return { status: "fail", reason: "Room load aborted" };
        }
      }
      const obj = allMeshes[meshIdx]!;
      let atlasIdx: number | undefined =
        normAtlasLookup.get(obj.name) ??
        normAtlasLookup.get(normalizeNodeName(obj.name)) ??
        (obj.parent
          ? (normAtlasLookup.get(obj.parent.name) ??
            normAtlasLookup.get(normalizeNodeName(obj.parent.name)))
          : undefined);
      if (atlasIdx === undefined) {
        const stripped = obj.name.replace(/_\d+$/, "");
        atlasIdx =
          normAtlasLookup.get(stripped) ??
          normAtlasLookup.get(normalizeNodeName(stripped));
      }
      const lmTex = atlasIdx !== undefined ? (atlasMap.get(atlasIdx) ?? null) : null;

      const geo = obj.geometry;
      if (!geo.attributes.uv1 && geo.attributes.uv) {
        geo.setAttribute("uv1", geo.attributes.uv);
      }

      obj.castShadow = false;
      obj.receiveShadow = false;

      const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
      for (const m of mats) {
        // The moving candle and orrery each carry a rectangular contact
        // texture. Spread only its inner penumbra onto the central walnut.
        if (manifest.id === "arcane-sanctum" && m instanceof THREE.MeshBasicMaterial &&
            /^(West|East) shadow and glow$/.test(m.name) && m.map && m.transparent) {
          const west = m.name.startsWith("West");
          const sign = west ? 1 : -1;
          const position = geo.getAttribute("position");
          const uv = geo.getAttribute("uv");
          for (let i = 0; i < position.count; i++) {
            const inner = west ? uv.getX(i) : 1 - uv.getX(i);
            if (inner < 0.5) continue;
            // Authored patches are 0.5 metres across. Preserve texel scale
            // over the props and extend the light 12 cm beyond the edge.
            position.setX(i, position.getX(i) + sign * 0.12);
            uv.setX(i, uv.getX(i) + sign * 0.24);
          }
          geo.computeBoundingBox();
          geo.computeBoundingSphere();
          m.customProgramCacheKey = () => "sanctum-contact-" + m.name;
          m.onBeforeCompile = shader => {
            shader.fragmentShader = shader.fragmentShader.replace("#include <map_fragment>", `
              float u = ${west ? "vMapUv.x" : "1.0 - vMapUv.x"};
              float edge = clamp((u - 0.80) / 0.44, 0.0, 1.0);
              float taper = 0.80 + 0.20 * (1.0 - pow(1.0 - edge, 2.2));
              float s = u < 0.80 ? u : taper;
              vec2 coord = vec2(${west ? "s" : "1.0 - s"}, vMapUv.y);
              diffuseColor *= texture2D(map, coord);
              diffuseColor.a *= 1.0 - smoothstep(0.0, 1.0, edge);
            `);
          };
        }
        if (!(m instanceof THREE.MeshStandardMaterial) || wiredMats.has(m)) {
          continue;
        }
        wiredMats.add(m);

        const isEmissive = m.name.startsWith("Emiss_");
        const isGlass = m.name.startsWith("Glass");
        const isPlant = m.name.startsWith("Plant");
        const isFloor = matchesMaterialList(m.name, heroCfg.floorMaterialNames);
        const isHeroTable = matchesMaterialList(
          m.name,
          heroCfg.tableMaterialNames,
        );
        const isHeroChair = matchesMaterialList(
          m.name,
          heroCfg.chairMaterialNames,
        );

        if (m.map) m.map.anisotropy = maxAniso;

        // Eliminate accidental BlendKit alphaMode:"BLEND" X-ray depth bugs on opaque furniture.
        if (isGlass) {
          m.transparent = true;
          m.depthWrite = false;
          m.opacity = 0.22;
          m.side = THREE.DoubleSide;
        } else if (isPlant) {
          m.transparent = false;
          m.depthWrite = true;
          m.alphaTest = 0.42;
          m.side = THREE.DoubleSide;
        } else {
          m.transparent = false;
          m.depthWrite = true;
          m.opacity = 1.0;
          m.alphaTest = 0.0;
          m.alphaMap = null;
          // Preserve GLTFLoader's default FrontSide backface culling on solid meshes
          // while honoring explicit glTF doubleSided: true for thin room props.
        }

        // Restore full physical dielectric specular response on Hero Trio materials.
        if (
          (isFloor || isHeroTable || isHeroChair) &&
          m instanceof THREE.MeshPhysicalMaterial
        ) {
          m.specularColor.setHex(0xffffff);
          m.specularIntensity = 1.0;
        }

        if (isFloor && floorDetail) {
          m.map = floorDetail.diffuse;
          m.normalMap = floorDetail.normal;
          m.normalScale.set(1.22, 1.22);
          m.roughnessMap = floorDetail.rough;
          m.roughness = 0.68;
          m.metalness = 0.02;
          m.color.setHex(0xc8a382);
        }

        // Keep the table grain visible without competing with pale card faces.
        const skylight = isHeroTable ? manifest.hero?.skylight : undefined;
        if (isHeroTable && !skylight) m.color.multiply(new THREE.Color(0x756366));
        if (isHeroTable && m instanceof THREE.MeshPhysicalMaterial) {
          m.clearcoat = 0.14;
          m.clearcoatRoughness = 0.42;
        }

        if (isHeroChair) {
          m.color.setHex(0xf2dec8);
          m.roughness = 0.44;
          m.envMapIntensity = 1.45;
          if (m instanceof THREE.MeshPhysicalMaterial) {
            m.clearcoat = 0.24;
            m.clearcoatRoughness = 0.34;
          }
          m.onBeforeCompile = (shader) => {
            shader.fragmentShader = shader.fragmentShader
              .replace(
                "#include <map_fragment>",
                `#include <map_fragment>
                float chairLum = dot(diffuseColor.rgb, vec3(0.299, 0.587, 0.114));
                float isDarkBack = 1.0 - smoothstep(0.03, 0.12, chairLum);
                vec3 warmEspresso = vec3(0.11, 0.072, 0.052) + diffuseColor.rgb * 1.4;
                diffuseColor.rgb = mix(diffuseColor.rgb * vec3(1.08, 1.02, 0.96), warmEspresso, isDarkBack);`,
              )
              .replace(
                "#include <roughnessmap_fragment>",
                `#include <roughnessmap_fragment>
                roughnessFactor = clamp(roughnessFactor * 0.72, 0.26, 0.56);`,
              );
          };
          m.customProgramCacheKey = () => "spellwake-hero-chair-v2";
        }

        if (!isEmissive && !isGlass && !isHeroChair && lmTex) {
          const useTableDetail = isHeroTable && tableDetail !== null;
          const useFloorPom = isFloor && floorDetail !== null;
          const maxRoomY = matMaxRoomY.get(m);
          const needsOverheadCut =
            !isFloor &&
            !isHeroTable &&
            (maxRoomY === undefined ||
              (maxRoomY > 0 && maxRoomY * 2.0 >= manifest.overheadCutawayY));

          m.onBeforeCompile = (shader) => {
            shader.uniforms.uBakedMode = bakedUniform;
            if (needsOverheadCut) {
              shader.uniforms.uOverheadCut = overheadCutUniform;
              shader.uniforms.uOverheadCutY = { value: manifest.overheadCutawayY };
              shader.vertexShader =
                `varying float vCutWorldY;\n` +
                shader.vertexShader.replace(
                  "#include <worldpos_vertex>",
                  `#include <worldpos_vertex>
                  vCutWorldY = (modelMatrix * vec4(transformed, 1.0)).y;`,
                );
              shader.fragmentShader =
                `uniform float uBakedMode;\nuniform float uOverheadCut;\nuniform float uOverheadCutY;\nvarying float vCutWorldY;\n` +
                shader.fragmentShader.replace(
                  "#include <clipping_planes_fragment>",
                  `#include <clipping_planes_fragment>
                  if (uOverheadCut > 0.5 && vCutWorldY > uOverheadCutY) discard;`,
                );
            } else {
              shader.fragmentShader =
                `uniform float uBakedMode;\n` + shader.fragmentShader;
            }

            if (useTableDetail && tableDetail) {
              shader.uniforms.uHeroDetailOn = heroDetailUniform;
              shader.uniforms.uTableDirection = tableDirection;
              shader.uniforms.uTableDetailDiff = { value: tableDetail.diffuse };
              shader.uniforms.uTableDetailNorm = { value: tableDetail.normal };
              shader.uniforms.uTableDetailRough = { value: tableDetail.rough };
              shader.uniforms.uTableDetailHeight = {
                value: tableDetail.height,
              };
              shader.vertexShader =
                `uniform float uTableDirection;\nvarying vec3 vHeroWorldPos;\n` +
                shader.vertexShader.replace(
                  "#include <worldpos_vertex>",
                  `#include <worldpos_vertex>
                  vHeroWorldPos = (modelMatrix * vec4(transformed, 1.0)).xyz;
                  vHeroWorldPos.xz *= uTableDirection;`,
                );
              shader.fragmentShader =
                `varying vec3 vHeroWorldPos;
                uniform float uHeroDetailOn;
                uniform float uTableDirection;
                uniform sampler2D uTableDetailDiff;
                uniform sampler2D uTableDetailNorm;
                uniform sampler2D uTableDetailRough;
                uniform sampler2D uTableDetailHeight;\n` +
                shader.fragmentShader
                  .replace(
                    "#include <map_fragment>",
                    `#include <map_fragment>
                    if (uHeroDetailOn > 0.5) {
                      vec2 tUv = vHeroWorldPos.xz * 0.048;
                      float isTableTop = smoothstep(0.55, 0.85, abs(normalize(vNormal).y));
                      vec3 dWood = texture2D(uTableDetailDiff, tUv).rgb;
                      float dH = texture2D(uTableDetailHeight, tUv).r;
                      vec3 richWood = diffuseColor.rgb * mix(vec3(1.0), dWood * vec3(1.52, 1.26, 1.02), 0.74);
                      richWood *= mix(0.86, 1.06, smoothstep(0.15, 0.82, dH));
                      diffuseColor.rgb = mix(diffuseColor.rgb, richWood, isTableTop);
                    }`,
                  )
                  .replace(
                    "#include <roughnessmap_fragment>",
                    `#include <roughnessmap_fragment>
                    if (uHeroDetailOn > 0.5) {
                      float dRough = texture2D(uTableDetailRough, vHeroWorldPos.xz * 0.048).g;
                      float isTopR = smoothstep(0.55, 0.85, abs(normalize(vNormal).y));
                      float satinWoodRough = mix(0.42, 0.68, dRough);
                      roughnessFactor = mix(roughnessFactor, satinWoodRough, isTopR);
                    }`,
                  )
                  .replace(
                    "#include <normal_fragment_maps>",
                    `#include <normal_fragment_maps>
                    if (uHeroDetailOn > 0.5) {
                      float isTopN = smoothstep(0.55, 0.85, abs(normalize(vNormal).y));
                      if (isTopN > 0.01) {
                        vec3 detN = texture2D(uTableDetailNorm, vHeroWorldPos.xz * 0.048).xyz * 2.0 - 1.0;
                        detN.xy *= 0.75 * isTopN * uTableDirection;
                        normal = normalize(normal + vec3(detN.x, 0.0, detN.y) * 0.55);
                      }
                    }`,
                  );
            }

            if (useFloorPom && floorDetail) {
              shader.uniforms.uHeightMap = { value: floorDetail.height };
              shader.uniforms.uPomScale = pomScaleUniform;
              shader.fragmentShader =
                `uniform sampler2D uHeightMap;\nuniform float uPomScale;\n` +
                shader.fragmentShader
                  .replace(
                    "#include <map_fragment>",
                    `vec2 pomUv = vMapUv;
                    float pomHeight = texture2D( uHeightMap, vMapUv ).r;
                    if (uPomScale > 0.0001) {
                      vec3 dPosX = dFdx( -vViewPosition );
                      vec3 dPosY = dFdy( -vViewPosition );
                      vec2 dUvX = dFdx( vMapUv );
                      vec2 dUvY = dFdy( vMapUv );
                      vec3 N = normalize( vNormal );
                      vec3 T = normalize( dPosX * dUvY.t - dPosY * dUvX.t );
                      vec3 B = normalize( -dPosX * dUvY.s + dPosY * dUvX.s );
                      vec3 V = normalize( vViewPosition );
                      float ndotv = abs(dot(V, N));
                      float effScale = uPomScale * smoothstep(0.06, 0.38, ndotv);
                      if (effScale > 0.0001) {
                        vec3 viewTS = normalize( vec3( dot(V, T), dot(V, B), max(0.32, ndotv) ) );
                        const float numLayers = 6.0;
                        float layerDepth = 1.0 / numLayers;
                        float curLayerDepth = 0.0;
                        vec2 deltaUv = (viewTS.xy / viewTS.z) * effScale / numLayers;
                        vec2 curUv = vMapUv;
                        float curHeight = 1.0 - texture2D( uHeightMap, curUv ).r;
                        for (int i = 0; i < 6; i++) {
                          if (curLayerDepth >= curHeight) break;
                          curUv -= deltaUv;
                          curHeight = 1.0 - texture2D( uHeightMap, curUv ).r;
                          curLayerDepth += layerDepth;
                        }
                        vec2 prevUv = curUv + deltaUv;
                        float afterDepth = curHeight - curLayerDepth;
                        float beforeDepth = (1.0 - texture2D( uHeightMap, prevUv ).r) - curLayerDepth + layerDepth;
                        float weight = clamp(afterDepth / max(0.0001, afterDepth - beforeDepth), 0.0, 1.0);
                        pomUv = mix(curUv, prevUv, weight);
                        pomHeight = texture2D( uHeightMap, pomUv ).r;
                      }
                    }
                    float grooveMask = smoothstep(0.18, 0.62, pomHeight);
                    #ifdef USE_MAP
                      vec4 sampledDiffuseColor = texture2D( map, pomUv );
                      #ifdef DECODE_VIDEO_TEXTURE
                        sampledDiffuseColor = sRGBTransferEOTF( sampledDiffuseColor );
                      #endif
                      sampledDiffuseColor.rgb *= mix(0.28, 1.0, grooveMask);
                      diffuseColor *= sampledDiffuseColor;
                    #endif`,
                  )
                  .replace(
                    "#include <roughnessmap_fragment>",
                    `#include <roughnessmap_fragment>
                    roughnessFactor = mix(0.99, roughnessFactor, grooveMask);`,
                  )
                  .replaceAll("vNormalMapUv", "pomUv")
                  .replaceAll("vRoughnessMapUv", "pomUv");
            }

            shader.fragmentShader = shader.fragmentShader
              .replace(
                "#include <lights_fragment_begin>",
                `#include <lights_fragment_begin>
                if (uBakedMode > 0.5) {
                  reflectedLight.directDiffuse = vec3(0.0);
                  irradiance = vec3(0.0);
                }`,
              )
              .replace(
                "#include <lights_fragment_end>",
                `if (uBakedMode > 0.5) {
                  iblIrradiance = vec3(0.0);
                }
                #include <lights_fragment_end>`,
              );
          };

          const cutTag = needsOverheadCut ? ":cut" : "";
          m.customProgramCacheKey = () =>
            (useFloorPom
              ? "spellwake-baked-floor-pom-v8"
              : useTableDetail
                ? "spellwake-baked-hero-table-v8"
                : "spellwake-baked-hybrid-v6") + cutTag;
        }

        if (skylight) addSkylightReflection(m, skylight, heroDetailUniform);

        if (!isHeroChair) {
          bakedMatRecords.push({
            mat: m,
            lightMap: lmTex,
            bakedIntensity: manifest.lightmapHeadroom * Math.PI,
            isEmissive,
            isGlass,
          });
        }
      }
    }

    batchTableProps(model);
    effects = await mountRoomEffects(model, options.loadCandleFlow, manifest.id);
    if (options.signal?.aborted) {
      disposePartial();
      return { status: "fail", reason: "Room load aborted" };
    }

    // 5. Align room so native table center rests cleanly at (0, 0, 0)
    const [cx, cy, cz] = manifest.tableCenterThree;
    const worldScale = manifest.worldScale;
    const innerOffset = new THREE.Group();
    innerOffset.position.set(-cx, -cy, -cz);
    innerOffset.add(model);

    // 6. Real-time specular-only lights at Blender fixture coordinates
    const specLightsGroup = new THREE.Group();
    specLightsGroup.name = "spellwake-room-specular-lights";
    for (const spec of manifest.specularLights) {
      const distWorld = spec.distance * worldScale;
      const intenWorld = spec.intensity * 8.5;
      if (spec.kind === "spot" && spec.targetThree) {
        const spot = new THREE.SpotLight(
          new THREE.Color(spec.color),
          intenWorld,
          distWorld,
          spec.angle ?? 1.0,
          spec.penumbra ?? 0.72,
          1.75,
        );
        spot.position.set(...spec.posThree);
        spot.target.position.set(...spec.targetThree);
        spot.castShadow = false;
        specLightsGroup.add(spot, spot.target);
      } else {
        const pt = new THREE.PointLight(
          new THREE.Color(spec.color),
          intenWorld,
          distWorld,
          1.75,
        );
        pt.position.set(...spec.posThree);
        pt.castShadow = false;
        specLightsGroup.add(pt);
      }
    }
    innerOffset.add(specLightsGroup);

    const root = new THREE.Group();
    root.name = `spellwake-room:${options.roomId}`;
    root.add(innerOffset);
    root.rotation.y = manifest.recommendedYawRad;
    root.scale.setScalar(worldScale);

    // 7. Wire dynamic dining chairs for 2P / 4P / 6P alignment + moving contact shadows
    const chairPattern = normalizeNodeName(heroCfg.chairNodePattern);
    const diningChairs: THREE.Object3D[] = [];
    model.traverse((node) => {
      const clean = normalizeNodeName(node.name);
      if (chairPattern && clean.includes(chairPattern)) {
        const parentClean = normalizeNodeName(node.parent?.name ?? "");
        if (!parentClean.includes(chairPattern)) {
          diningChairs.push(node);
        }
      }
    });

    let chairNearLocalX = manifest.chairNearLocalX;
    let chairFarLocalX = manifest.chairFarLocalX;
    let chairCenterLocalZ = -0.048;
    let chairBaseY = 0;
    const chairRotNear = new THREE.Euler();
    const chairRotFar = new THREE.Euler();

    if (diningChairs.length >= 2) {
      const xs = diningChairs.map((c) => c.position.x);
      const zs = diningChairs.map((c) => c.position.z);
      const midX = (Math.min(...xs) + Math.max(...xs)) * 0.5;
      chairCenterLocalZ = (Math.min(...zs) + Math.max(...zs)) * 0.5;
      const nearChair =
        diningChairs.find((c) => c.position.x < midX) ?? diningChairs[0]!;
      const farChair =
        diningChairs.find((c) => c.position.x > midX) ??
        diningChairs[diningChairs.length - 1]!;
      chairNearLocalX = nearChair.position.x;
      chairFarLocalX = farChair.position.x;
      chairRotNear.copy(nearChair.rotation);
      chairRotFar.copy(farChair.rotation);
      chairBaseY = nearChair.position.y;

      const aoTex = createContactAoTexture();
      ownedTextures.push(aoTex);
      const shadowGeo = new THREE.PlaneGeometry(0.68, 0.68);
      ownedGeometries.push(shadowGeo);
      const shadowMat = new THREE.MeshBasicMaterial({
        map: aoTex,
        transparent: true,
        opacity: 0.55,
        depthWrite: false,
      });
      ownedMaterials.push(shadowMat);

      for (const chair of diningChairs) {
        const pad = new THREE.Mesh(shadowGeo, shadowMat);
        pad.rotation.x = -Math.PI / 2;
        pad.position.set(0, 0.008, 0);
        chair.add(pad);
      }
    }

    // In chair-row coordinates, a signed glTF extra gives the maximum
    // travel from the authored position toward the left (-Z) or right (+Z).
    // Read it once. Moving these nodes must never change the seat transforms.
    const edgeProps = model.children.flatMap((node) => {
      const travel = node.userData.spellwakeTableEdge;
      return typeof travel === "number" && Number.isFinite(travel) && travel !== 0
        ? [{ node, travel, origin: node.position.z, limit: node.userData.spellwakeEdgeLimit }]
        : [];
    });
    const alignEdgeProps = (): void => {
      for (const { node, travel, origin, limit } of edgeProps) {
        const direction = Math.sign(travel);
        let extent = 0;
        for (const chair of diningChairs) {
          if (!chair.visible) continue;
          const offset = (chair.position.z - chairCenterLocalZ) * direction;
          extent = Math.max(extent, offset);
        }
        // Outermost settings leave the table as additional seats fill it.
        if (typeof limit === "number") node.visible = extent <= limit;
        node.position.z = origin + direction * Math.min(extent, Math.abs(travel));
      }
    };

    const alignChairsToSeatCount = (seatCount: number): void => {
      if (diningChairs.length < 2) return;
      const clamped = Math.max(2, Math.min(diningChairs.length, seatCount));
      const perSide = Math.ceil(clamped / 2);
      const span = manifest.chairSpan;
      const offsets: number[] =
        perSide === 1
          ? [0]
          : Array.from(
              { length: perSide },
              (_, i) => -span * 0.5 + (span * i) / (perSide - 1),
            );

      const slots: Array<{ x: number; z: number; rot: THREE.Euler }> = [];
      for (const dz of offsets) {
        slots.push({
          x: chairNearLocalX,
          z: chairCenterLocalZ + dz,
          rot: chairRotNear,
        });
      }
      for (const dz of offsets) {
        if (slots.length >= clamped) break;
        slots.push({
          x: chairFarLocalX,
          z: chairCenterLocalZ + dz,
          rot: chairRotFar,
        });
      }

      for (let i = 0; i < diningChairs.length; i++) {
        const chair = diningChairs[i]!;
        const slot = slots[i];
        if (!slot) {
          chair.visible = false;
          continue;
        }
        chair.visible = true;
        chair.position.set(slot.x, chairBaseY, slot.z);
        chair.rotation.copy(slot.rot);
      }
      alignEdgeProps();
    };

    const alignChairsToPlaymats = (
      targets: readonly { worldX: number; worldZ: number }[],
    ): void => {
      if (diningChairs.length === 0 || targets.length === 0) return;
      root.updateMatrixWorld(true);
      const chairParent = diningChairs[0]!.parent ?? model;
      chairParent.updateMatrixWorld(true);

      // Determine geometrically which local X side maps to positive world Z (viewer side).
      const probeNear = new THREE.Vector3(
        chairNearLocalX,
        chairBaseY,
        chairCenterLocalZ,
      );
      const probeFar = new THREE.Vector3(
        chairFarLocalX,
        chairBaseY,
        chairCenterLocalZ,
      );
      chairParent.localToWorld(probeNear);
      chairParent.localToWorld(probeFar);
      const nearSideIsPosZ = probeNear.z >= probeFar.z;
      const posZChair = nearSideIsPosZ
        ? { x: chairNearLocalX, rot: chairRotNear }
        : { x: chairFarLocalX, rot: chairRotFar };
      const negZChair = nearSideIsPosZ
        ? { x: chairFarLocalX, rot: chairRotFar }
        : { x: chairNearLocalX, rot: chairRotNear };

      const tmp = new THREE.Vector3();
      for (let i = 0; i < diningChairs.length; i++) {
        const chair = diningChairs[i]!;
        const target = targets[i];
        if (!target) {
          chair.visible = false;
          continue;
        }
        tmp.set(target.worldX, 0, target.worldZ);
        chairParent.worldToLocal(tmp);
        const side = target.worldZ >= 0 ? posZChair : negZChair;
        chair.visible = true;
        chair.position.set(side.x, chairBaseY, tmp.z);
        chair.rotation.copy(side.rot);
      }
      alignEdgeProps();
    };

    const setOverheadCutaway = (enabled: boolean): void => {
      overheadCutUniform.value = enabled ? 1.0 : 0.0;
      for (const fixture of overheadFixtures) {
        fixture.visible = !enabled;
      }
    };

    const applySettings = (
      profile: GraphicsProfile,
      mode: RenderLightingMode,
    ): void => {
      const isBaked = mode === "baked";
      bakedUniform.value = isBaked ? 1.0 : 0.0;
      pomScaleUniform.value = profile.pomScale;
      heroDetailUniform.value = profile.heroDetailEnabled ? 1.0 : 0.0;
      specLightsGroup.visible = isBaked && profile.specularLightsEnabled;

      const envScale = isBaked
        ? profile.roomEnvIntensityBaked
        : profile.roomEnvIntensityRaw;

      for (const rec of bakedMatRecords) {
        if (rec.isEmissive) {
          rec.mat.emissiveIntensity = isBaked ? 2.6 : 1.0;
          continue;
        }
        if (rec.isGlass) {
          rec.mat.opacity = 0.22;
          rec.mat.transparent = true;
          rec.mat.depthWrite = false;
          continue;
        }
        rec.mat.lightMap = isBaked ? rec.lightMap : null;
        rec.mat.lightMapIntensity = isBaked ? rec.bakedIntensity : 0.0;
        rec.mat.envMapIntensity = envScale;
        rec.mat.needsUpdate = true;
      }
    };

    options.onProgress?.(0.85);

    return {
      status: "success",
      data: {
        roomId: options.roomId,
        effects,
        manifest,
        root,
        envTexture,
          detailMaps: [
            ...(tableDetail ? Object.values(tableDetail) : []),
            ...(floorDetail ? [floorDetail.height] : []),
          ],
        envRotationY: manifest.recommendedYawRad + Math.PI,
        applySettings,
        alignChairsToSeatCount,
        alignChairsToPlaymats,
        setReversed(reversed) { tableDirection.value = reversed ? -1 : 1; },
        setOverheadCutaway,
        dispose(): void {
          root.removeFromParent();
          specLightsGroup.clear();
          disposePartial();
        },
      },
    };
  } catch (error: unknown) {
    disposePartial();
    const message =
      error instanceof Error ? error.message : "Failed to load 3D room bundle";
    return { status: "fail", reason: message };
  }
}
