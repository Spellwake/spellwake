import * as THREE from "three";

// Soft reflections of the baked scenery. Positions are in table units, with
// positive Z toward the near player. Tint values are authored in sRGB.
type Palette = [left: number, leftZ: number, right: number, rightZ: number, ambient: number, power: number];
const palettes = new Map<string, Palette>([
  ["arcane-sanctum",     [0xffb659, -4, 0x9585ff,  3, 0xb0a2ff, 0.72]],
  ["alchemist-workshop", [0x69ffe3, -3, 0xffae57,  5, 0x9dded9, 0.72]],
  ["cartographers-cabin",[0xffb858, -5, 0xffd391,  2, 0xffce87, 0.67]],
  ["the-glasshouse",     [0xffeda8, -5, 0xb7ea89,  4, 0xd6f4b1, 0.53]],
  ["clockmakers-loft",   [0xffc477,  3, 0xffe3ab, -5, 0xffd1a2, 0.62]],
  ["dragons-vault",      [0xff943d, -3, 0xffcd58,  6, 0xffac5e, 0.82]],
  ["moonveil-shrine",    [0xb09dff,  2, 0xffb381, -4, 0xadbfff, 0.75]],
  ["druids-circle",      [0xcdfd9a, -5, 0xffe29c,  3, 0xc6eea2, 0.55]],
  ["frostpine-refuge",   [0xffb460, -4, 0x91caff,  4, 0xa6d4ff, 0.86]],
  ["deepforge",          [0xff7426, -4, 0xff5919,  4, 0xff833c, 1.12]],
  ["mothlight-hollow",   [0x4be4ff, -4, 0x58caff,  2, 0x948aff, 1.10]],
]);

const spill = `
{
  vec2 dl = (vTablePoint.xy - uSpillSources.xy) * vec2(0.15, 0.12);
  vec2 dr = (vTablePoint.xy - uSpillSources.zw) * vec2(0.15, 0.12);
  vec2 pool = 1.0 / (1.0 + vec2(dot(dl,dl), dot(dr,dr)));
  float swTableRim = smoothstep(6.0, 13.0, abs(vTablePoint.y));
  vec3 bounce = uSpillLeft * pool.x * pool.x + uSpillRight * pool.y * pool.y;
  bounce += uSpillFill.rgb * (0.06 + 0.24 * swTableRim);
  // Work in linear light. Preserve the grain and weave even on dark fabric.
  vec3 change = bounce * (0.024 + gl_FragColor.rgb * 0.50)
              + gl_FragColor.rgb * (uSpillFill.rgb - 1.0) * 0.18;
  gl_FragColor.rgb += change * (uSpillFill.a * vTablePoint.z);
}
`;

/** One set of uniforms per match. No additional passes or shadow lights. */
export class TableAtmosphere {
  private readonly ambient = new THREE.Color();
  private readonly attached = new WeakSet<THREE.Material>();
  private readonly uniforms = {
    uSpillLeft: { value: new THREE.Color() },
    uSpillRight: { value: new THREE.Color() },
    uSpillSources: { value: new THREE.Vector4() },
    uSpillFill: { value: new THREE.Vector4(0, 0, 0, 0) },
  };

  sync(roomId: string | undefined, mats: readonly { cx: number; mw: number }[], reversed = false) {
    const palette = roomId && palettes.get(roomId);
    const { uSpillFill, uSpillSources, uSpillLeft, uSpillRight } = this.uniforms;
    if (!palette) {
      uSpillFill.value.w = 0;
      return;
    }
    const [left, lz, right, rz, ambient, power] = palette;
    // Follow the outer settings as the room loader slides them around seats.
    const sign = reversed ? -1 : 1;
    let min = -12;
    let max = 12;
    for (const { cx, mw } of mats) {
      min = Math.min(min, sign * cx - mw / 2);
      max = Math.max(max, sign * cx + mw / 2);
    }
    uSpillSources.value.set(min - 0.3, lz, max + 0.3, rz).multiplyScalar(sign);
    const tint = this.ambient.setHex(ambient);
    uSpillFill.value.set(tint.r, tint.g, tint.b, power);
    uSpillLeft.value.setHex(left);
    uSpillRight.value.setHex(right);
  }

  attachGroup(root: THREE.Object3D) {
    root.traverse(node => {
      if (!(node instanceof THREE.Mesh)) return;
      if (Array.isArray(node.material)) node.material.forEach(m => this.attach(m));
      else this.attach(node.material);
    });
  }

  attach(material: THREE.Material, cardLayer = false) {
    if (this.attached.has(material) || material.blending === THREE.AdditiveBlending) return;
    const custom = material instanceof THREE.ShaderMaterial;
    if (custom ? !material.fragmentShader.includes("#include <colorspace_fragment>")
               : !(material instanceof THREE.MeshStandardMaterial)) return;
    this.attached.add(material);
    const compile = material.onBeforeCompile;
    const key = material.customProgramCacheKey();
    material.customProgramCacheKey = () => key + (cardLayer ? ":spill-card" : ":spill");
    material.onBeforeCompile = (shader, renderer) => {
      compile.call(material, shader, renderer);
      Object.assign(shader.uniforms, this.uniforms);
      // CardLayers batches share a material. Only the board batch is at the
      // world origin. Camera-parented hands and standalone previews stay neutral.
      const vertex = `
        vec4 tableVertex = vec4(${custom ? "position" : "transformed"}, 1.0);
        float tableWeight = ${cardLayer ? "0.0" : "1.0"};
        #ifdef USE_INSTANCING
          tableVertex = instanceMatrix * tableVertex;
          ${cardLayer ? "tableWeight = 1.0 - step(0.001, length(modelMatrix[3].xyz));" : ""}
        #endif
        vTablePoint = vec3((modelMatrix * tableVertex).xz, tableWeight);
      `;
      shader.vertexShader = "varying vec3 vTablePoint;\n" + (custom
        ? shader.vertexShader.replace(/void\s+main\s*\(\s*(?:void)?\s*\)\s*\{/, "$&" + vertex)
        : shader.vertexShader.replace("#include <project_vertex>", "$&" + vertex));
      const output = shader.fragmentShader.includes("#include <tonemapping_fragment>")
        ? "#include <tonemapping_fragment>" : "#include <colorspace_fragment>";
      shader.fragmentShader = `
        varying vec3 vTablePoint;
        uniform vec3 uSpillLeft, uSpillRight;
        uniform vec4 uSpillFill, uSpillSources;
      ` + shader.fragmentShader.replace(output, spill + output);
    };
    material.needsUpdate = true;
  }
}
