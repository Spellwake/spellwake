import * as T from "three";

// One cut per panel. Local tile in panel texels, no extra full-size atlas.
type Die = { tex: T.DataTexture; rect: T.Vector4; foil: boolean };
const dies = new WeakMap<object, Die>();
export function disposeDie(map: T.Texture) {
  dies.get(map.image as object)?.tex.dispose();
  dies.delete(map.image as object);
}
export const pressPlates = new WeakMap<T.Texture, T.Texture>();
export function strike(
  ctx: CanvasRenderingContext2D,
  icon: ImageBitmap | HTMLImageElement | null,
  x: number,
  y: number,
  d: number,
  palette: readonly string[],
  ink: string | null = null,
) {
  if (dies.has(ctx.canvas)) throw Error("Overlapping dies");
  if (!icon) return;
  const cut = document.createElement("canvas");
  cut.width = cut.height = d;
  const g = cut.getContext("2d", { willReadFrequently: true });
  if (!g) throw Error("Set symbol canvas unavailable");
  const scale = d / Math.max(icon.width, icon.height);
  const width = icon.width * scale,
    height = icon.height * scale;
  g.drawImage(icon, (d - width) / 2, (d - height) / 2, width, height);
  const pad = Math.ceil(d * 0.125) + 4,
    n = d + pad * 2;
  const pixels = g.getImageData(0, 0, d, d).data;
  const alpha = new Float32Array(n * n);
  for (let j = 0; j < d; j++)
    for (let i = 0; i < d; i++)
      alpha[(j + pad) * n + i + pad] = pixels[4 * (j * d + i) + 3]! / 255;
  // Three passes of a separable box filter approximate a round die shoulder.
  function soften(src: Float32Array, r: number) {
    const buf = new Float32Array(n * n),
      out = new Float32Array(n * n);
    for (let p = 0; p < 3; p++) {
      for (let j = 0; j < n; j++) {
        let sum = 0;
        for (let i = 0; i < n; i++) {
          const k = j * n + i;
          if (i + r < n) sum += src[k + r]!;
          if (i > r) sum -= src[k - r - 1]!;
          buf[k] = sum / (2 * r + 1);
        }
      }
      for (let i = 0; i < n; i++) {
        let sum = 0;
        for (let j = 0; j < n; j++) {
          const k = j * n + i;
          if (j + r < n) sum += buf[k + r * n]!;
          if (j > r) sum -= buf[k - (r + 1) * n]!;
          out[k] = sum / (2 * r + 1);
        }
      }
      src = out;
    }
    return out;
  }
  const r = Math.max(1, Math.round(0.012 * d)),
    rim = soften(alpha, r),
    bed = soften(alpha, 2 * r);
  const data = new Uint8ClampedArray(4 * n * n);
  for (let i = 0; i < n * n; i++) {
    data[i * 4] = data[i * 4 + 1] = 128;
    data[i * 4 + 2] = alpha[i]! * 255;
    data[i * 4 + 3] = 255;
  }
  for (let j = r; j < n - r; j++)
    for (let i = r; i < n - r; i++) {
      const k = i + j * n;
      // Increasing coverage goes down into the paper. Encode that inward normal,
      // with a subtle outward roll around the shoulder and a softer basin.
      const slope = (h: number) =>
        (rim[k + h]! - rim[k - h]!) * 1.19 +
        (bed[k + h]! - bed[k - h]!) * 0.095;
      const u = slope(r),
        v = slope(r * n);
      data[4 * k] = 128 + 127 * u;
      data[4 * k + 1] = 128 + 127 * v;
      data[4 * k + 3] =
        255 - 78 * Math.min(1, Math.hypot(u, v)) * (0.54 + 0.46 * alpha[k]!);
    }
  const tex = new T.DataTexture(
    new Uint8Array(data.buffer),
    n,
    n,
    T.RGBAFormat,
  );
  tex.minFilter = T.LinearMipmapLinearFilter;
  tex.magFilter = T.LinearFilter;
  tex.generateMipmaps = true;
  tex.anisotropy = 8;
  tex.needsUpdate = true;
  const rect = new T.Vector4(
    (x - pad) / ctx.canvas.width,
    (y - pad) / ctx.canvas.height,
    ctx.canvas.width / n,
    ctx.canvas.height / n,
  );
  dies.set(ctx.canvas, { tex, rect, foil: !ink });
  // Tint the very same raster once. No displaced copies or painted shadows.
  const tint = g.createLinearGradient(0.18 * d, 0, 0.77 * d, d);
  palette.forEach((color, j) =>
    tint.addColorStop(j / (palette.length - 1), color),
  );
  g.globalCompositeOperation = "source-in";
  g.fillStyle = ink ?? tint;
  g.fillRect(0, 0, d, d);
  ctx.drawImage(cut, x, y);
}

export type Stock = "foil" | "board" | "linen" | "brass" | "flock";
export function dress(
  original: T.MeshPhysicalMaterial,
  category: Stock,
  grain: T.Texture,
  progress: { value: number },
) {
  const m = original.clone(),
    pack = category === "foil",
    metal = category === "brass",
    velvet = category === "flock";
  const originalCompile = original.onBeforeCompile;
  const die = m.map ? dies.get(m.map.image as object) : undefined;
  const plate = m.map ? pressPlates.get(m.map) : undefined;
  const pressed = !!plate;
  const key = [
    "pressed",
    !!die,
    pressed,
    category,
    original.customProgramCacheKey(),
  ].join(":");
  if (pack) {
    m.aoMapIntensity = 0.92;
    m.iridescence *= 0.78;
    m.clearcoat = 0.116;
    m.clearcoatRoughness = 0.22;
    m.normalScale.setScalar(0.75);
    m.envMapIntensity = 0.83;
  } else if (m.map && m.isMeshPhysicalMaterial) {
    m.clearcoat = 0.125;
    m.clearcoatRoughness = 0.33;
    m.iridescence *= 0.68;
  } else if (metal) {
    m.roughness = 0.27;
    m.metalness = 0.91;
  }
  if (m.map) m.map.anisotropy = 8;
  m.customProgramCacheKey = () => key;
  m.onBeforeCompile = function (shader, r) {
    originalCompile.call(this, shader, r);
    shader.uniforms.sealedOpenness = progress;
    shader.uniforms.fiber = { value: grain };
    if (die) {
      shader.uniforms.dieProfile = { value: die.tex };
      shader.uniforms.dieBounds = { value: die.rect };
      shader.uniforms.metalDie = { value: die.foil ? 1 : 0 };
    }
    if (pressed) shader.uniforms.plate = { value: plate };
    shader.vertexShader =
      `attribute vec4 _visibility;
    varying float occlusion;
    varying vec2 stockUV;
    uniform float sealedOpenness;
    ` +
      shader.vertexShader.replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
    float shutter=clamp(sealedOpenness*2.,0.,2.);
    occlusion=mix(mix(_visibility.x,_visibility.y,smoothstep(0.,1.,shutter)),_visibility.z,smoothstep(1.,2.,shutter));
    stockUV=uv;
    `,
      );
    shader.fragmentShader =
      `varying float occlusion;
    varying vec2 stockUV;
    uniform sampler2D fiber;
    ${pressed ? "uniform sampler2D plate;" : ""}
    ${die ? "uniform sampler2D dieProfile; uniform vec4 dieBounds; uniform float metalDie;" : ""}
    ` +
      shader.fragmentShader
        .replace(
          "#include <color_fragment>",
          `#include <color_fragment>
     vec3 detail=texture2D(fiber,stockUV*${pack ? "vec2(1.)" : "vec2(2.4,2.4)"}).rgb;
     float tooth=detail.b-.5;
     float stamp=0.;
     ${
       die
         ? `vec2 dieUV=(stockUV-dieBounds.xy)*dieBounds.zw;
     vec4 cutProfile=texture2D(dieProfile,dieUV);
     float inDie=gl_FrontFacing && all(lessThan(abs(dieUV-.5),vec2(.5))) ? 1. : 0.;
     vec2 inward=(cutProfile.rg*255.-128.)/127.*inDie;
     float coverage=cutProfile.b*inDie;
     float inlay=metalDie*coverage;`
         : ""
     }
     #ifdef USE_MAP
       vec3 printInk=diffuseColor.rgb;
       ${
         pressed
           ? `stamp=texture2D(plate,stockUV).r;
       float streak=.5+.5*sin(8.*stockUV.x-13.*stockUV.y+1.4*normalize(vViewPosition).x);
       printInk*=mix(1.,.92+.16*streak,stamp);`
           : ""
       }
       diffuseColor.rgb=mix(diffuseColor.rgb,printInk*vec3(1.04,.97,.83),stamp*.48);
       diffuseColor.rgb=pow(max(diffuseColor.rgb,vec3(0.)),vec3(1.055))*1.07;
     #endif
     ${
       pack
         ? `float heat=1.-smoothstep(.078,.087,min(stockUV.y,1.-stockUV.y));
      diffuseColor.rgb=mix(diffuseColor.rgb,diffuseColor.rgb*1.33+vec3(.055,.044,.035),heat);`
         : `diffuseColor.rgb*=1.+tooth*${velvet ? "0.45" : "0.14"};`
     }
     `,
        )
        .replace(
          "#include <metalnessmap_fragment>",
          `#include <metalnessmap_fragment>
     if(gl_FrontFacing){
      ${
        pack
          ? `roughnessFactor=clamp(roughnessFactor*.67+.058+detail.g*.057-.063*heat,.16,.58);
       metalnessFactor=clamp(metalnessFactor*.83+.082+.53*heat+.13*stamp,0.,.93);`
          : `roughnessFactor=clamp(roughnessFactor*1.08+tooth*.32+.028,.22,.98);
       #ifdef USE_MAP
        float foilMask=stamp;
        roughnessFactor=mix(roughnessFactor,.228+tooth*.09,foilMask);
        metalnessFactor=mix(metalnessFactor,.82,foilMask*.86);
       #endif`
      }
      ${
        die
          ? `
       roughnessFactor=mix(roughnessFactor,.245+.036*tooth,inlay);
       metalnessFactor=mix(metalnessFactor,.785,inlay);`
          : ""
      }
     }
     `,
        )
        .replace(
          "#include <normal_fragment_maps>",
          `#include <normal_fragment_maps>
    vec3 u=dFdx(-vViewPosition),v=dFdy(-vViewPosition);
    vec2 du=dFdx(stockUV),dv=dFdy(stockUV);
    vec3 tanU=(u*dv.y-v*du.y)*sign(du.x*dv.y-du.y*dv.x);
    vec2 press=vec2(dFdx(stamp),dFdy(stamp));
    if(dot(tanU,tanU)>1.e-22){
      tanU=normalize(tanU);
      vec3 tanV=normalize(cross(normal,tanU))*-1.;
      vec2 slopes=${pack ? "vec2(0.)" : "(detail.rg*2.-1.)*.91"};

      vec3 relief=vec3(press.x,press.y,0.)*${pressed ? ".79" : ".16"};
      ${
        die
          ? `
      vec3 alongV=(v*du.x-u*dv.x)*sign(du.x*dv.y-du.y*dv.x);
      if(dot(alongV,alongV)>1.e-22)tanV=normalize(alongV);
      slopes=slopes*(1.-.8*inlay)+inward*mix(1.,.19+.81*coverage,metalDie)*mix(.55,${pack ? ".95" : "1.09"},metalDie);`
          : ""
      }
      normal=normalize(normal+slopes.x*tanU+slopes.y*tanV+relief);
    }
    `,
        )
        .replace(
          "#include <opaque_fragment>",
          `
    ${die ? `outgoingLight*=mix(1.,cutProfile.a,inDie);` : ""}
    float contact=clamp(occlusion,0.,1.);
    outgoingLight*=mix(vec3(.185,.133,.106),vec3(1.),pow(contact,1.36));
    #include <opaque_fragment>`,
        );
  };
  m.needsUpdate = true;
  return m;
}
