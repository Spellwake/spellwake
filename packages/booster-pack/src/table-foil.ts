import type * as THREE from "three";
import { acquireTablePrint, type TablePrint } from "./table-foil-print";
import { FOIL_PRINT_GLSL } from "./foil-material";

export type { TablePrint };
export { createFoilCache, loadFoilField } from "./foil-fields";

const basis = /* glsl */ `
  varying vec3 vWorldPos;
  varying vec3 vWorldNormal;
  varying vec3 vWorldTangent;
  varying vec3 vWorldBitangent;
`;

/**
 * Apply the full print shader before wear, room lighting and shadows.
 * The mesh and camera supply real tilt through the world-space view vector.
 * Disposing cancels an in-flight bind and releases only this card's lease.
 */
export function attachTableFoil(
  material: THREE.MeshStandardMaterial,
  texture: THREE.Texture,
  print: TablePrint,
  redraw: () => void,
  options?: Parameters<typeof acquireTablePrint>[3],
): () => void {
  const controller = new AbortController();
  const { signal } = controller;
  let release: (() => void) | undefined;
  const compile = material.onBeforeCompile;
  const cacheKey = material.customProgramCacheKey;
  const baseKey = cacheKey.call(material);
  void acquireTablePrint(texture, print, signal, options).then(
    (lease) => {
      if (signal.aborted) {
        lease.release();
        return;
      }
      release = lease.release;
      material.onBeforeCompile = (shader, renderer) => {
        compile.call(material, shader, renderer);
        Object.assign(shader.uniforms, lease.uniforms);
        shader.vertexShader = basis + shader.vertexShader.replace(
          "#include <project_vertex>",
          `#include <project_vertex>
          vWorldPos = (modelMatrix * vec4(transformed, 1.)).xyz;
          vWorldNormal = normalize(mat3(modelMatrix) * objectNormal);
          vWorldTangent = normalize(modelMatrix[0].xyz);
          vWorldBitangent = normalize(modelMatrix[1].xyz);`,
        );
        shader.fragmentShader = shader.fragmentShader
          .replace("void main() {", FOIL_PRINT_GLSL + "\nvoid main() {")
          .replace("#include <map_fragment>", "diffuseColor.rgb *= foilPrint(vMapUv);");
      };
      material.customProgramCacheKey = () => baseKey + ":table-foil";
      material.needsUpdate = true;
      redraw();
    },
    (error: unknown) => {
      if (!signal.aborted) console.error("Could not load foil", print.finish, error);
    },
  );
  return () => {
    controller.abort();
    if (!release) return;
    material.onBeforeCompile = compile;
    material.customProgramCacheKey = cacheKey;
    // A pile reuses the material across printings. Drop cached uniforms before
    // releasing their textures, even when the next card has the same finish.
    material.dispose();
    material.needsUpdate = true;
    release();
    release = undefined;
  };
}
