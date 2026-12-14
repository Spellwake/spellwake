import * as T from "three";
import { mountRoomCandles } from "./room-candles";

export interface RoomEffects {
  /** Set by Three only when at least one animated mesh is in the rendered view. */
  readonly drawn: boolean;
  beginFrame(seconds: number): void;
  dispose(): void;
}

type Tick = (seconds: number) => void;

// A soft, depth-tested aureole at the optical center of the source. Keeping
// it in the prop hierarchy gives it the same culling and travel as the lamp.
function glow(anchor: T.Object3D, diameter: number, color: number) {
  const strength = { value: 0 };
  const halo = new T.Mesh(new T.PlaneGeometry(diameter, diameter), new T.ShaderMaterial({
    name: "Local glow",
    uniforms: { strength, tint: { value: new T.Color(color) } },
    transparent: true,
    depthWrite: false,
    toneMapped: false,
    blending: T.AdditiveBlending,
    vertexShader: `
      varying vec2 p;
      void main() {
        p = uv * 2. - 1.;
        vec4 center = modelViewMatrix[3];
        center.xy += position.xy * length(modelViewMatrix[0].xyz);
        gl_Position = projectionMatrix * center;
      }`,
    fragmentShader: `
      varying vec2 p;
      uniform vec3 tint;
      uniform float strength;
      void main() {
        float r2 = dot(p,p);
        float falloff = exp(-5.8*r2) * (1. - smoothstep(.5,1.,r2));
        gl_FragColor = vec4(tint, strength*falloff);
        #include <colorspace_fragment>
      }`,
  }));
  halo.name = "Local glow";
  anchor.add(halo);
  return strength;
}

function distillation(node: T.Object3D, drop: T.Mesh): Tick {
  // The emitter is 15 mm above the authored bead and the receiver is 22 mm below.
  // Reflect the window in the liquid as the bead stretches.
  drop.material = new T.ShaderMaterial({
    name: "Condensation",
    toneMapped: false,
    vertexShader: `
      varying vec3 n;
      void main() {
        n = normalMatrix * normal;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.);
      }`,
    fragmentShader: `
      varying vec3 n;
      void main() {
        vec3 N = normalize(n);
        float rim = pow(1. - abs(N.z), 2.);
        float glint = pow(max(0.,dot(N,normalize(vec3(-.4,.59,.65)))),16.);
        vec3 liquid = mix(vec3(.018,.33,.59),vec3(.53,.98,1.),.36-.32*N.y+rim);
        gl_FragColor = vec4(liquid + glint, 1.);
        #include <colorspace_fragment>
      }`,
  });
  const impact = { value: 1 };
  const water = new T.Mesh(new T.CircleGeometry(.0118, 40), new T.ShaderMaterial({
    name: "Distillate",
    toneMapped: false,
    uniforms: { impact },
    vertexShader: `
      varying vec2 p;
      void main() {
        p = uv * 2. - 1.;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.);
      }`,
    fragmentShader: `
      varying vec2 p;
      uniform float impact;
      void main() {
        float r = length(p);
        float lip = smoothstep(.69,1.,r);
        float t = r - 1.19*sqrt(impact);
        float wave = exp(-67.*t*t)*sin(22.*t)*(1.-impact);
        float light = dot(p,vec2(-.61,.78));
        float glint = exp(-136.*pow(abs(light-.32+wave*.36),2.));
        vec3 body = mix(vec3(.003,.04,.081),vec3(.03,.26,.32),.5-.48*light);
        vec3 edge = vec3(.23,.69,.82) * pow(max(light,0.),3.);
        vec3 color = mix(body,edge,lip) + vec3(.47,.86,1.) *
          (.38*glint*(1.-lip) + .68*max(wave,0.) + .76*exp(-28.*impact-5.*r*r));
        gl_FragColor = vec4(color,1.);
        #include <colorspace_fragment>
      }`,
  }));
  water.name = "Receiver";
  water.rotation.x = -Math.PI / 2;
  water.position.y = -.022;
  node.add(water);

  return (seconds) => {
    const phase = (seconds + 1.17) % 2.78;
    const growth = T.MathUtils.smoothstep(phase, 0, 1.88);
    const release = T.MathUtils.smoothstep(phase, 1.68, 2.02);
    const fall = T.MathUtils.clamp((phase - 2.02) / .16, 0, 1);
    impact.value = phase < 2.18 ? 1 : Math.min(1, (phase - 2.18) / .49);
    const width = .09 + 1.07 * growth - .22 * release + .11 * fall;
    const height = width * (1 + .68 * release * (1 - fall));
    drop.scale.set(width, height, width);
    drop.position.y = .015 - .0035 * height - .033 * fall * fall;
    drop.visible = phase < 2.18;
  };
}

function animateProp(node: T.Object3D): Tick {
  const mesh = node.children[0];
  if (!(mesh instanceof T.Mesh)) throw new Error("Missing animated room mesh");
  switch (node.userData.spellwakeMotion) {
    case "orrery":
      // The wires and their planets share one pivot inside the engraved scale.
      node.scale.setScalar(.94);
      return t => { node.rotation.y = -t * (Math.PI / 36); };
    case "drop":
      return distillation(node, mesh);
    case "star": {
      const light = glow(node, .204, 0x4cbdff);
      const material = mesh.material as T.MeshBasicMaterial;
      return t => {
        const pulse = .5 + .34 * Math.sin(1.48 * t) + .16 * Math.sin(2.71 * t + .51);
        light.value = .33 + .37 * pulse;
        material.color.setRGB(.67 + .55 * pulse, .74 + .55 * pulse, 1.35);
        node.rotation.y = .31 * t;
      };
    }
    case "embers": {
      const light = glow(node, .237, 0xff7022);
      const heat = { value: 0 };
      // The actual iron cage occludes this band of coals.
      mesh.material = new T.ShaderMaterial({
        name: "Coals",
        toneMapped: false,
        uniforms: { heat },
        vertexShader: `
          varying vec3 p;
          void main() {
            p = position * 1000.;
            gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.);
          }`,
        fragmentShader: `
          varying vec3 p;
          uniform float heat;
          void main() {
            float a = atan(p.z,p.x);
            float flecks = .26*cos(a*41.+p.y*.43) + .17*sin(23.*a-p.y*.62);
            float bed = .46 + flecks + .15*cos(13.*a) + .24*heat;
            vec3 c = mix(vec3(.24,.013,.003),vec3(1.,.19,.012),smoothstep(.2,.8,bed));
            c += vec3(.48,.44,.099)*smoothstep(.76,1.22,bed);
            gl_FragColor = vec4(c,1.);
            #include <colorspace_fragment>
          }`,
      });
      return t => {
        const pulse = .53 + .24 * Math.sin(3.4 * t) + .14 * Math.sin(6.7 * t) + .08 * Math.sin(13 * t);
        light.value = .18 + .33 * pulse;
        heat.value = pulse;
      };
    }
    default:
      throw new Error("Unknown room motion");
  }
}

export async function mountRoomEffects(
  model: T.Object3D,
  loadFlow?: () => Promise<Uint8Array>,
): Promise<RoomEffects | undefined> {
  const ticks: Tick[] = [];
  let drawn = false;
  const markDrawn = () => { drawn = true; };
  for (const setting of model.children) {
    for (const node of setting.children) {
      if (node.userData.spellwakeMotion === undefined) continue;
      ticks.push(animateProp(node));
      node.traverse(part => {
        if (part instanceof T.Mesh) part.onBeforeRender = markDrawn;
      });
    }
  }
  const flames = await mountRoomCandles(model, loadFlow);
  if (!ticks.length && !flames) return;
  for (const setting of model.children) {
    for (const flame of setting.children) {
      if (flame.name !== "Spirit flame") continue;
      const light = glow(flame, 2.5, 0x4bdcff);
      const phase = flame.position.x * 3.7;
      ticks.push(t => {
        light.value = .35 + .065 * Math.sin(5.3 * t + phase) + .06 * Math.sin(9.1 * t + phase);
      });
    }
  }
  return {
    get drawn() { return drawn || !!flames?.drawn; },
    beginFrame(seconds) {
      drawn = false;
      for (const tick of ticks) tick(seconds);
      flames?.beginFrame(seconds);
    },
    // The room loader owns the scene graph, including glow and water meshes.
    dispose() { flames?.dispose(); },
  };
}
