import { Vector2, Vector3, type MeshStandardMaterial } from "three";
import type { RoomHeroConfig } from "./room-manifest";

/**
 * Intersect the reflected eye ray with a finite skylight in table space.
 * For a level surface the projection is affine, so only the soft pane edges
 * need per-pixel work. No extra camera, render target or scene light.
 */
export function addSkylightReflection(
  material: MeshStandardMaterial,
  light: NonNullable<RoomHeroConfig["skylight"]>,
  enabled: { value: number },
): void {
  const compile = material.onBeforeCompile;
  const baseKey = material.customProgramCacheKey();
  material.customProgramCacheKey = () => baseKey + ":skylight-v1";
  material.onBeforeCompile = (shader, renderer) => {
    compile.call(material, shader, renderer);
    shader.uniforms.uSkylightCenter = { value: new Vector3(...light.center) };
    shader.uniforms.uSkylightSize = { value: new Vector2(...light.size) };
    shader.uniforms.uSkylightPower = { value: light.intensity };
    shader.uniforms.uSkylightEnabled = enabled;
    shader.vertexShader =
      `uniform vec3 uSkylightCenter;
       uniform vec2 uSkylightSize;
       varying vec3 vSkylight;
      ` +
      shader.vertexShader.replace(
        "#include <project_vertex>",
        `#include <project_vertex>
        // Express the camera in local metres, including the room scale.
        vec3 eye = (inverse(modelMatrix) * vec4(cameraPosition, 1.0)).xyz;
        float reach = (uSkylightCenter.y - position.y) / max(0.001, eye.y - position.y);
        vec2 hit = position.xz + (position.xz - eye.xz) * reach;
        vec2 offset = hit - uSkylightCenter.xz;
        vSkylight = vec3(mat2(0.866, 0.5, -0.5, 0.866) * offset / uSkylightSize,
                         smoothstep(0.95, 1.0, normal.y) * step(0.0, reach));`,
      );
    shader.fragmentShader =
      `uniform float uSkylightPower;
       uniform float uSkylightEnabled;
       varying vec3 vSkylight;
      ` +
      shader.fragmentShader.replace(
        "#include <lights_fragment_end>",
        `#include <lights_fragment_end>
        if (uSkylightEnabled > 0.5 && vSkylight.z > 0.0) {
          float fibre = clamp(diffuseColor.r * 5.0, 0.0, 1.0);
          vec2 uv = vSkylight.xy + (fibre - 0.5) * 0.057;
          float blur = 0.082 * roughnessFactor + 0.012;
          vec2 edge = 1.0 - smoothstep(vec2(0.33), vec2(0.58), abs(uv));
          vec2 gap = smoothstep(vec2(0.0), vec2(blur), abs(fract(uv * 3.0 + 0.5) - 0.5) / 3.0);
          float panes = mix(0.24, 1.0, gap.x * gap.y) * edge.x * edge.y;
          float haze = max(0.0, 1.0 - dot(uv, uv) * 2.25);
          float energy = (panes + haze * 0.26) * uSkylightPower * vSkylight.z;
          reflectedLight.indirectSpecular += vec3(0.46, 0.74, 1.0) * energy * (0.46 + fibre);
        }`,
      );
  };
}
