import * as T from "three";
import { wickVolume } from "./wick";

export interface RoomCandles {
  /** True only if a flame passed frustum and parent visibility checks this frame. */
  readonly drawn: boolean;
  beginFrame(seconds: number): void;
  dispose(): void;
}

/** Candle sockets travel with their authored prop group as the seats change. */
export async function mountRoomCandles(
  model: T.Object3D,
  loadFlow?: () => Promise<Uint8Array>,
): Promise<RoomCandles | undefined> {
  const sockets: { parent: T.Object3D; position: T.Vector3; height: number; spirit: boolean }[] = [];
  for (const parent of model.children) {
    for (const key of ["spellwakeCandles", "spellwakeSpiritLamps"]) {
      const entries: unknown = parent.userData[key];
      if (entries === undefined) continue;
      if (!Array.isArray(entries)) throw new Error("Invalid candle list");
      for (const point of entries) {
        if (!Array.isArray(point) || point.length !== 4 || !point.every(Number.isFinite) ||
            point[3] <= 0 || point[3] > 0.15) throw new Error("Invalid candle socket");
        sockets.push({
          parent, position: new T.Vector3(point[0], point[1], point[2]),
          height: point[3], spirit: key === "spellwakeSpiritLamps",
        });
      }
    }
  }
  if (!sockets.length) return;
  if (!loadFlow) throw new Error("Missing candle flow source");
  const gas = wickVolume(await loadFlow());
  const clock = { value: 0 };
  const bounds = new T.BoxGeometry(1.6, 2, 1.6);
  const flameMaterial = (spirit: boolean) => new T.ShaderMaterial({
    name: spirit ? "Spirit light" : "Candlelight",
    defines: spirit ? { SPIRIT: 1 } : {},
    transparent: true,
    depthWrite: false,
    toneMapped: false,
    uniforms: { gas: { value: gas }, clock },
    vertexShader: `
      varying vec3 entry, eye;
      varying float seed;
      void main() {
        entry = position;
        eye = (inverse(modelMatrix) * vec4(cameraPosition, 1.)).xyz;
        seed = dot(modelMatrix[3].xyz, vec3(1.3, 2.2, .74));
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.);
      }`,
    fragmentShader: `
      uniform highp sampler3D gas;
      uniform float clock;
      varying vec3 entry, eye;
      varying float seed;
      void main() {
        vec3 rd = normalize(entry - eye);
        vec3 exitDist = (vec3(.8, 1., .8) - sign(rd)*entry) / max(abs(rd), vec3(.0001));
        float stepSize = min(exitDist.x, min(exitDist.y, exitDist.z)) / 28.;
        vec3 p = entry + vec3(0., .5, 0.) + .5 * stepSize * rd;
        float t = clock + seed;
        float sway = .085*sin(3.5*t) + .049*sin(6.7*t+.7);
        float lengthScale = .96 + .056*sin(t*5.3) + .038*sin(t*9.1);
        vec3 radiance = vec3(0.);
        float transmission = 1.;
        for (int j = 0; j < 28; ++j, p += rd * stepSize) {
          float h = p.y / lengthScale;
          vec2 q = p.xz - vec2(sway, .056*cos(5.2*t)) * h*h;
          float halo = exp(-10.*dot(q,q) - 5.*(h-.34)*(h-.34));
          radiance += vec3(.41, .116, .012)*halo*stepSize;
          if (h <= -.015 || h >= 1.22 || dot(q,q) > .125) continue;
          // Advect the same turbulent volume as Wick through the hot outer sheet.
          vec4 flow = texture(gas, vec3(q*.37, .21*h) + vec3(.12*t,seed,-.39*t)) * 2. - 1.;
          q += (.012 + .067*h*h)*flow.rg;
          h += .09*flow.b*h;
          float radius = .17 * pow(max(.001, 1.-h), .76) * smoothstep(-.06,.19,h);
          float d = length(q) - radius + flow.a*.014;
          float envelope = 1. - smoothstep(.88,1.07,h);
          float skin = exp(-1150.*d*d)*envelope;
          float body = (1.-smoothstep(-.03,.035,d))*envelope;
          float core = body*(1.-smoothstep(.04,.5,h));
          vec3 color = vec3(6.,1.64,.12)*body + vec3(8.,3.5,.32)*skin;
          color += vec3(9.,10.,5.6)*core + vec3(.4,1.2,5.)*skin*(1.-smoothstep(.04,.17,h));
          radiance += transmission*color*stepSize;
          transmission *= exp(-4.*body*stepSize);
        }
        #ifdef SPIRIT
          // Blue alcohol flame with a white throat and a saturated turquoise edge.
          radiance = mat3(.025,.28,.95, .13,.63,.52, .84,.49,.32) * radiance;
        #endif
        vec3 rgb = 1. - exp(-radiance);
        float alpha = max(1.-transmission, max(rgb.r, max(rgb.g, rgb.b)));
        if (alpha < .003) discard;
        gl_FragColor = vec4(rgb / alpha, alpha);
        #include <colorspace_fragment>
      }`,
  });
  let drawn = false;
  const materials = new Map<boolean, T.ShaderMaterial>();
  for (const { parent, position, height, spirit } of sockets) {
    const material = materials.get(spirit) ?? flameMaterial(spirit);
    materials.set(spirit, material);
    const mesh = new T.Mesh(bounds, material);
    mesh.name = spirit ? "Spirit flame" : "Candle flame";
    const width = spirit ? height * 1.38 : height;
    mesh.scale.set(width, height, width);
    mesh.position.copy(position);
    mesh.position.y += height * 0.5;
    mesh.onBeforeRender = () => { drawn = true; };
    parent.add(mesh);
  }
  return {
    get drawn() { return drawn; },
    beginFrame(seconds) {
      clock.value = seconds;
      drawn = false;
    },
    // The room owns the mesh geometry and material, including partial loads.
    dispose: () => gas.dispose(),
  };
}
