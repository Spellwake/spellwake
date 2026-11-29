import * as THREE from "three";
import type { PackTier, SidePrint } from "./pack-print";

/**
 * What the opening stage and the library stills share: the studio the foil
 * mirrors, its lights and the Pack Architecture v3 optical foil material, so
 * a pack on the shelf and a pack being opened are the exact same object.
 */

/** Parse "#rrggbb" or "#rrggbbaa" into a colour and its alpha. */
export function colour(hex: string): { color: THREE.Color; alpha: number } {
  const value = hex.replace("#", "");
  const color = new THREE.Color(`#${value.slice(0, 6)}`);
  const alpha = value.length >= 8 ? parseInt(value.slice(6, 8), 16) / 255 : 1;
  return { color, alpha };
}

/**
 * Balanced dark studio with softboxes calibrated for full-bleed printed foil
 * (crisp metallic sheen with zero white washout).
 */
function studio(renderer: THREE.WebGLRenderer): THREE.Texture {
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
  // Soft fill behind the camera so front artwork stays saturated and legible.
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
  return target.texture;
}

/** Light a scene with the studio and its key, rim and fill. Returns the environment to dispose. */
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

const STYLE_INDEX: Record<PackTier, number> = {
  draft: 0,
  play: 1,
  set: 2,
  collector: 3,
  jumpstart: 4,
  vintage: 0,
};

/**
 * Printed Pack Architecture v3 foil material: tinted lacquer over metallic
 * Mylar, tier-specific optical diffraction / spot-UV / collector holographic
 * grating & 4-point glints on the front, and bare satin silver inside the pouch.
 */
export function foilMaterial(
  maps: SidePrint,
  tier: PackTier = "play",
  isFront = true,
): THREE.MeshPhysicalMaterial {
  const clearcoat =
    tier === "collector" || tier === "set"
      ? 0.52
      : tier === "play"
        ? 0.42
        : 0.22;
  const clearcoatRoughness =
    tier === "collector" || tier === "play" ? 0.22 : 0.34;
  const material = new THREE.MeshPhysicalMaterial({
    map: maps.color,
    normalMap: maps.normal,
    normalScale: new THREE.Vector2(0.75, 0.75),
    roughnessMap: maps.finish,
    metalnessMap: maps.finish,
    iridescenceMap: maps.finish,
    roughness: 1,
    metalness: 1,
    iridescence: tier === "collector" ? 0.92 : 0.48,
    iridescenceIOR: 1.38,
    iridescenceThicknessRange: [180, 620],
    clearcoat,
    clearcoatRoughness,
    envMapIntensity: 1.05,
    alphaTest: 0.5,
    side: THREE.DoubleSide,
  });

  const styleValue = STYLE_INDEX[tier];
  const frontFlag = isFront ? 1.0 : 0.0;

  material.onBeforeCompile = (shader) => {
    shader.uniforms.uPackStyle = { value: styleValue };
    shader.uniforms.uPackFront = { value: frontFlag };
    shader.uniforms.uPackLightDir = {
      value: new THREE.Vector3(-0.45, 0.58, 0.68).normalize(),
    };

    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        `#include <common>
        varying vec2 vPackUv;
        varying vec3 vPackWorldPos;
        varying vec3 vPackWorldNorm;`,
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
        vPackUv = uv;
        vec4 packWp = modelMatrix * vec4(transformed, 1.0);
        vPackWorldPos = packWp.xyz;
        vPackWorldNorm = normalize(mat3(modelMatrix) * objectNormal);`,
      );

    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
        uniform float uPackStyle;
        uniform float uPackFront;
        uniform vec3 uPackLightDir;
        varying vec2 vPackUv;
        varying vec3 vPackWorldPos;
        varying vec3 vPackWorldNorm;

        vec3 packFoilSpectrum(float t) {
          return 0.5 + 0.5 * cos(6.28318 * (t + vec3(0.0, 0.33, 0.67)));
        }`,
      )
      .replace(
        "#include <map_fragment>",
        [
          "#include <map_fragment>",
          // Bare satin silver inside the pouch when torn open; lifted metallic print outside.
          "diffuseColor.rgb = gl_FrontFacing ? mix(diffuseColor.rgb, sqrt(diffuseColor.rgb), 0.16) : vec3(0.62, 0.60, 0.57);",
        ].join("\n"),
      )
      .replace(
        "#include <dithering_fragment>",
        `
        if (gl_FrontFacing && uPackFront > 0.5) {
          vec2 fUv = vPackUv;
          vec3 V = normalize(cameraPosition - vPackWorldPos);
          vec3 N = normalize(vPackWorldNorm);
          vec3 L = normalize(uPackLightDir);
          vec3 H = normalize(V + L);
          float ndotv = clamp(dot(N, V), 0.0, 1.0);
          float ndoth = clamp(dot(N, H), 0.0, 1.0);
          float fresnel = pow(1.0 - ndotv, 3.0);
          float pouchBody = smoothstep(0.048, 0.095, min(fUv.y, 1.0 - fUv.y));

          // Satin metallic highlight visible through full-bleed print (calibrated against blowout).
          float baseSpec = pow(ndoth, 24.0) * 0.055 + fresnel * 0.05;
          gl_FragColor.rgb += vec3(0.95, 0.97, 1.0) * baseSpec;

          if (uPackStyle > 0.5 && uPackStyle < 1.5) {
            // PLAY BOOSTER: radial sunburst diffraction behind floating set emblem.
            vec2 d = fUv - vec2(0.5, 0.365);
            float dist = length(d);
            float ang = atan(d.y, d.x);
            float burst = pow(0.5 + 0.5 * cos(ang * 18.0 + dot(V, vec3(3.2, 1.5, 0.0))), 3.0);
            float radialFade = exp(-dist * 3.0) * pouchBody;
            vec3 irid = mix(vec3(0.45, 0.78, 1.0), packFoilSpectrum(dist * 1.4 + ndotv * 0.7 + 0.55), 0.55);
            gl_FragColor.rgb += irid * burst * radialFade * (0.11 + 0.16 * pow(ndoth, 7.0));
          } else if (uPackStyle > 1.5 && uPackStyle < 2.5) {
            // SET BOOSTER: sleek diagonal high-gloss spot-UV foil sweep.
            float diag = fUv.x * 0.85 + fUv.y * 0.65 - dot(V.xy, vec2(0.9, 0.5)) - dot(L.xy, vec2(0.45, 0.25));
            float band = exp(-pow(fract(diag * 0.85 + 0.5) - 0.5, 2.0) * 52.0);
            vec3 warmSheen = mix(vec3(1.0, 0.84, 0.56), vec3(0.76, 0.86, 1.0), fUv.y);
            gl_FragColor.rgb += warmSheen * band * (0.11 + 0.16 * pow(ndoth, 9.0)) * pouchBody;
          } else if (uPackStyle > 2.5 && uPackStyle < 3.5) {
            // COLLECTOR BOOSTER: crossed holographic micro-grating + emerald/violet/gold shimmer + 4-pt glints.
            float g1 = sin((fUv.x + fUv.y) * 160.0 + ndotv * 8.0);
            float g2 = sin((fUv.x - fUv.y) * 160.0 - ndotv * 8.0);
            float grating = 0.5 + 0.5 * (g1 * g2);
            float phase = (fUv.x * 0.75 - fUv.y * 0.45) * 1.35 + dot(V.xy, vec2(1.4, 0.8)) + dot(L.xy, vec2(0.7, 0.4));
            float s = fract(phase);
            vec3 cEmerald = vec3(0.14, 0.90, 0.64);
            vec3 cViolet  = vec3(0.64, 0.34, 0.98);
            vec3 cGold    = vec3(0.98, 0.78, 0.30);
            vec3 holoCol = s < 0.333 ? mix(cEmerald, cViolet, s * 3.0)
                         : (s < 0.666 ? mix(cViolet, cGold, (s - 0.333) * 3.0)
                                      : mix(cGold, cEmerald, (s - 0.666) * 3.0));
            float holoPower = (0.10 + 0.20 * pow(ndoth, 5.5) + 0.12 * fresnel) * (0.65 + 0.35 * grating);
            gl_FragColor.rgb += holoCol * holoPower * pouchBody;

            vec2 glintCenters[3];
            glintCenters[0] = vec2(0.32, 0.64);
            glintCenters[1] = vec2(0.70, 0.52);
            glintCenters[2] = vec2(0.50, 0.33);
            float glintSum = 0.0;
            for (int i = 0; i < 3; i++) {
              vec2 p = (fUv - glintCenters[i]) * vec2(1.0, 1.82);
              float star = exp(-abs(p.x) * 46.0 - abs(p.y) * 8.0) + exp(-abs(p.y) * 46.0 - abs(p.x) * 8.0);
              float core = exp(-dot(p, p) * 260.0);
              float flash = pow(max(0.0, sin(phase * 6.28318 + float(i) * 2.1)), 10.0);
              glintSum += (star * 0.55 + core * 0.85) * flash;
            }
            gl_FragColor.rgb += vec3(1.0, 0.92, 0.68) * glintSum * 0.42;
          } else if (uPackStyle > 3.5) {
            // JUMPSTART BOOSTER: emerald-botanical satin sheen + subtle gold shimmer.
            float satinBand = exp(-pow((fUv.y - 0.52 - V.y * 0.35 + L.x * 0.18), 2.0) * 14.0);
            vec3 botanical = mix(vec3(0.24, 0.78, 0.44), vec3(0.92, 0.78, 0.42), fresnel * 0.75 + 0.25 * fUv.x);
            gl_FragColor.rgb += botanical * (satinBand * 0.11 + fresnel * 0.09) * pouchBody;
          }
        }
        #include <dithering_fragment>`,
      );
  };
  material.customProgramCacheKey = () => `spellwake-pack-v3-${tier}-${frontFlag}`;
  return material;
}
