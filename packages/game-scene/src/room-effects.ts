import * as T from "three";
import { fitIslandOutlet } from "./island-outlet";
import { mountRoomCandles } from "./room-candles";

export interface RoomEffects {
  /** Set by Three only when at least one animated mesh is in the rendered view. */
  readonly drawn: boolean;
  beginFrame(seconds: number): void;
  dispose(): void;
}

type Tick = (seconds: number) => void;

export const ISLAND_HORIZON = 0xc5e1f0;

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

// The two identical bulbs are authored on opposite sides of the neck. Sweep
// the sand along their inner contour, keeping the free surface inside the glass.
function sandVolume(mesh: T.Mesh) {
  const fill = { value: 0 };
  const upright = { value: 0 };
  mesh.material = new T.ShaderMaterial({
    name: "Hourglass sand",
    uniforms: { fill, upright },
    vertexShader: `
      uniform float fill, upright;
      varying vec3 grain;
      varying float shade;
      float radius(float y) {
        // Inner wall in millimetres, measured outwards from the neck.
        return min(min(2. + .82*y, 23.5 + .12*y), 28. - .31*max(0.,y-38.));
      }
      void main() {
        float y = abs(position.y) * 1000.;
        float t = (y-1.)/43.;
        vec2 dir = normalize(position.xz);
        float rise = 42.*pow(fill,.46);
        float pile = 26.*pow(fill,.88);
        float low = mix(53.-pile, 1., upright);
        float high = mix(53., 1.+rise, upright);
        float side = 4.*upright*(1.-upright);
        float h = mix(mix(low,high,t), 2.+50.*t, side);
        float tip = 1.-step(1.5,y);
        h -= tip * (1.-side) * (1.-upright) * 11.*sqrt(fill);
        // Let the full pile slide along the side as the cage rolls over.
        float down = sign(position.y);
        dir.x = mix(dir.x, down*max(-.18,down*dir.x), side);
        float r = radius(h) * mix(min(1.,sqrt(fill*4.)),1.,upright);
        if (tip > .5 || y > 43.5 && length(position.xz)<.005) r = .4;
        grain = vec3(dir.x*r, sign(position.y)*h, dir.y*r);
        shade = .79 + .17 * dir.x + .13 * dir.y;
        if (tip > .5 || y>43.5) shade = 1.18;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(grain*.001,1.);
      }`,
    fragmentShader: `
      varying vec3 grain;
      varying float shade;
      void main() {
        vec3 p = fract(floor(grain*3.5)*.1031);
        p += dot(p,p.yzx+33.33);
        float fleck = fract((p.x+p.y)*p.z);
        gl_FragColor = vec4(vec3(.87,.51,.18) * shade * (.78+.39*fleck),1.);
        #include <colorspace_fragment>
      }`,
  });
  return (fraction: number, top: number) => {
    mesh.visible = fraction > .00001;
    fill.value = fraction;
    upright.value = top;
  };
}

function hourglass(cage: T.Object3D): Tick {
  const part = (name: string) => {
    const child = cage.children.find(item => item.userData.hourglassPart === name);
    if (!(child instanceof T.Mesh)) throw new Error("Missing hourglass " + name);
    return child;
  };
  const bulbs = [sandVolume(part("upper")), sandVolume(part("lower"))] as const;
  const stream = part("sand");
  const mesh = part("glass");
  // Thin glass on the turned hourglass mesh. Keep the stream visible and
  // avoid a second scene pass for transmission through a 58 mm bulb.
  mesh.material = new T.ShaderMaterial({
    name: "Blown glass",
    transparent: true,
    depthWrite: false,
    vertexShader: `
      varying vec3 n, eye;
      void main() {
        vec4 p = modelViewMatrix * vec4(position, 1.);
        eye = -p.xyz;
        n = normalMatrix * normal;
        gl_Position = projectionMatrix * p;
      }`,
    fragmentShader: `
      varying vec3 n, eye;
      void main() {
        vec3 N = normalize(n);
        vec3 r = reflect(-normalize(eye), N);
        float rim = pow(1. - clamp(dot(N,normalize(eye)),0.,1.), 2.3);
        float sky = pow(max(0.,dot(r, normalize(vec3(-.71,.44,.52)))),24.);
        float lamp = pow(max(0.,dot(r, normalize(vec3(.86,.2,.48)))),42.);
        vec3 color = vec3(.26,.54,.67) + vec3(.49,.62,.64)*sky + vec3(.98,.52,.14)*lamp;
        gl_FragColor = vec4(color, min(.88, .078 + .64*rim + .76*sky + .84*lamp));
        #include <colorspace_fragment>
      }`,
  });
  const restingY = cage.position.y;
  const interval = 5 * 60;
  const turnaround = 30;
  return seconds => {
    // The first pour lasts five minutes. Turn at each five-minute boundary,
    // counting the motion inside the next interval so it never adds drift.
    const cycle = Math.floor(seconds / interval);
    const phase = seconds % interval;
    const turning = cycle > 0 && phase < turnaround;
    const inverted = (turning ? cycle - 1 : cycle) % 2 === 1;
    const delay = cycle > 0 ? turnaround : 0;
    const pourTime = phase - delay;
    const fill = turning ? 1 : pourTime / (interval - delay);
    const turn = turning ? T.MathUtils.smootherstep(phase, 2, turnaround - 2) : 0;
    const lift = turning ? T.MathUtils.smootherstep(phase, .5, 3)
      * (1 - T.MathUtils.smootherstep(phase, turnaround - 3, turnaround - .5)) : 0;
    cage.position.y = restingY + .035 * lift;
    cage.rotation.z = Math.PI * ((inverted ? 1 : 0) + turn);
    bulbs[inverted ? 1 : 0](1 - fill, 1);
    bulbs[inverted ? 0 : 1](fill, T.MathUtils.smoothstep(turn, .03, .99));

    // Last grains fall clear of the neck before the pause and lift.
    const tail = turning ? phase / .13 : 0;
    stream.visible = tail < 1;
    if (!stream.visible) return;
    stream.rotation.z = inverted ? Math.PI : 0;
    const fall = (seconds * .112) % .0016 + .053 * tail;
    stream.position.y = inverted ? fall : -fall;
    stream.scale.y = (turning ? 1 : Math.min(1, pourTime / .13)) * (1 - tail);
  };
}


function animateProp(node: T.Object3D, dialStart: number): Tick {
  const mesh = node.children[0];
  if (!(mesh instanceof T.Mesh)) throw new Error("Missing animated room mesh");
  switch (node.userData.spellwakeMotion) {
    case "clock-hour":
      return t => { node.rotation.y = -2 * Math.PI * ((dialStart + t) % 43200) / 43200; };
    case "clock-minute":
      return t => { node.rotation.y = -2 * Math.PI * ((dialStart + t) % 3600) / 3600; };
    case "clock-second":
      return t => { node.rotation.y = -2 * Math.PI * ((dialStart + t) % 60) / 60; };
    case "clock-drive":
      return t => { node.rotation.y = -2 * Math.PI * t / 240; };
    case "clock-pinion":
      // 32 teeth driving 20. The half-tooth offset is built into the pinion.
      return t => { node.rotation.y = 2 * Math.PI * t / 240 * (32 / 20); };
    case "clock-balance":
      return t => { node.rotation.y = Math.sin(Math.PI * t / 6) * .06; };
    case "lantern": {
      // The hanger is fixed above the wick. Only the cage follows the swell.
      const wick = new T.Group();
      wick.position.y = -.084;
      node.add(wick);
      const light = glow(wick, .29, 0xffa43e);
      const phase = node.position.x * 2.9;
      return t => {
        node.rotation.z = .035 * Math.sin(.46 * t) + .008 * Math.sin(.68 * t + phase);
        node.rotation.x = .018 * Math.sin(.46 * t + .72);
        light.value = .61 + .035 * Math.sin(1.2 * t + phase) + .012 * Math.sin(2.1 * t);
      };
    }
    case "compass":
      return t => { node.rotation.y = .035 * Math.sin(.48 * t); };
    case "hourglass":
      return hourglass(node);
    case "tide": {
      // Modulate the existing floor material so the reflected stripes stay on
      // the floor and never wash over the cards. No additional draw or lights.
      const time = { value: 0 };
      const material = mesh.material as T.MeshBasicMaterial;
      material.onBeforeCompile = shader => {
        shader.uniforms.tideTime = time;
        shader.fragmentShader = "uniform float tideTime;\n" + shader.fragmentShader.replace(
          "#include <map_fragment>",
          `#include <map_fragment>
          vec2 q = (vMapUv - .5) * 6.8;
          float s = q.x - .61*q.y;
          float window = exp(-1.3*s*s) * smoothstep(.0,.11,abs(mod(s+.21,.48)-.24));
          float a = 3.3*q.x + 17.*q.y + sin(q.x*11.+tideTime*.86);
          float b = 9.*q.x - 5.*q.y + sin(q.y*8.-tideTime*.45);
          float wave = .5+.25*sin(a+tideTime*.63)+.25*sin(b-tideTime*.74);
          float ripple = .48 + .52 * pow(1. - abs(sin(a*1.1 + sin(b + tideTime*.83))), 3.);
          diffuseColor.rgb += window * (.12 + wave*wave*ripple) * vec3(.026,.091,.168);`,
        );
      };
      return t => { time.value = t; };
    }
    case "orrery":
      // The wires and their planets share one pivot inside the engraved scale.
      node.scale.setScalar(.94);
      return t => { node.rotation.y = -t * (Math.PI / 150); };
    case "drop":
      return distillation(node, mesh);
    case "star": {
      const light = glow(node, .204, 0x4cbdff);
      const material = mesh.material as T.MeshBasicMaterial;
      return t => {
        const pulse = .5 + .17 * Math.sin(.42 * t) + .08 * Math.sin(.73 * t + .51);
        light.value = .33 + .37 * pulse;
        material.color.setRGB(.67 + .55 * pulse, .74 + .55 * pulse, 1.35);
        node.rotation.y = .025 * t;
      };
    }
    case "lava": {
      // Advect only the baked crust. The stone banks and their contact light stay fixed.
      const material = mesh.material as T.MeshBasicMaterial;
      const time = { value: 0 };
      material.onBeforeCompile = shader => {
        shader.uniforms.lavaTime = time;
        shader.fragmentShader = "uniform float lavaTime;\n" + shader.fragmentShader.replace(
          "#include <map_fragment>",
          `vec2 bank = vMapUv;
          float tide = sin(bank.y * 18. + lavaTime * .34);
          vec2 uvFlow = bank + vec2(-lavaTime * .023 + .018 * tide, .006 * sin(bank.x * 21. - lavaTime * .56));
          vec3 hot = texture2D(map, uvFlow).rgb;
          float pulse = sin(bank.x * 14. + bank.y * 8. - lavaTime * .73);
          diffuseColor.rgb *= hot * (.97 + .13 * pulse) + vec3(.045, .009, .001) * (1. + tide);`,
        );
      };
      return t => { time.value = t; };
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

function animateIslands(model: T.Object3D, ticks: Tick[], markDrawn: () => void): void {
  const reducedMotion = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const clock = { value: 0 };
  const streams = new Set<T.MeshBasicMaterial>();
  if (!reducedMotion) ticks.push(seconds => { clock.value = seconds; });
  for (const island of model.children) {
    if (island.userData.skySea && island instanceof T.Mesh && island.material instanceof T.MeshBasicMaterial && island.material.map) {
      const tex = island.material.map;
      // Fade the finite cloud sheet into the sky, independent of UV drift.
      island.material.onBeforeCompile = shader => {
        shader.vertexShader = "varying vec2 cloudXZ;\n" + shader.vertexShader.replace(
          "#include <begin_vertex>", "$&\ncloudXZ = position.xz;",
        );
        shader.uniforms.horizon = { value: new T.Color(ISLAND_HORIZON) };
        shader.fragmentShader = "varying vec2 cloudXZ; uniform vec3 horizon;\n" + shader.fragmentShader.replace(
          "#include <colorspace_fragment>",
          `#include <colorspace_fragment>
           float haze = smoothstep(4.0, 6.4, max(abs(cloudXZ.x), abs(cloudXZ.y)));
           gl_FragColor.rgb = mix(gl_FragColor.rgb, linearToOutputTexel(vec4(horizon, 1.)).rgb, haze);`,
        );
      };
      island.onBeforeRender = markDrawn;
      if (!reducedMotion) ticks.push(t => {
        tex.offset.x = 0.038 * Math.sin(0.009 * t);
        tex.offset.y = 0.015 * Math.sin(0.011 * t);
      });
    }
    if (!island.userData.skyDrift) continue;
    fitIslandOutlet(island);
    const base = island.position.y, phase = island.position.z * 13;
    island.traverse(o => {
      if (!(o instanceof T.Mesh)) return;
      o.onBeforeRender = markDrawn;
      if (!o.userData.skyWater || !(o.material instanceof T.MeshBasicMaterial)) return;
      // Three culls against the static sphere, even at the widest sway.
      o.geometry.computeBoundingSphere();
      o.geometry.boundingSphere.radius += Math.hypot(.0035, .0012);
      const m = o.material;
      if (streams.has(m)) return;
      streams.add(m);
      m.transparent = true;
      m.depthWrite = false;
      m.forceSinglePass = true;
      // V is time of flight along a ballistic ribbon. A streak covers more
      // distance per second as it approaches the clouds below the island.
      m.onBeforeCompile = shader => {
        shader.uniforms.cascadeTime = clock;
        const globals = "uniform float cascadeTime; varying vec3 vCascade;\n";
        shader.vertexShader = globals + shader.vertexShader.replace(
          "#include <begin_vertex>",
          `#include <begin_vertex>
           float seed = dot(modelMatrix[3].xz, vec2(0.83, 1.17));
           vCascade = vec3(uv, seed);
           float fall = clamp(uv.y, 0., 1.);
           float sway = fall * smoothstep(.32, .72, fall);
           float wave = fall * 19.0 - cascadeTime * 18.0 + seed + uv.x * 1.3;
           transformed.x += sway * (.0025*sin(wave) + .001*cos(2.13*wave));
           transformed.z += .0012 * sway * sin(1.47*wave + uv.x * 7.0);`
        );
        shader.fragmentShader = globals + shader.fragmentShader.replace(
          "#include <color_fragment>",
          `#include <color_fragment>
           float stream = vCascade.x;
           float h = vCascade.y;
           float seed = vCascade.z;
           float time = cascadeTime * (.60 + .09*sin(seed));
           float travel = h - time;
           float rush = 0.5 + 0.5*sin(23.0*travel + seed + 2.4*sin(14.0*stream + seed));
           float spray = 0.5 + 0.5*cos(39.0*travel + 5.0*stream + 2.5*sin(19.0*stream - seed + time*2.0));
           float streak = smoothstep(.42,.89,.67*rush + .33*spray);
           float edge = smoothstep(.25,.5,abs(stream-.5));
           float crest = 1. - smoothstep(.025,.115,abs(h - .15 + .065*(spray-.5)));
           float mist = smoothstep(.64, 1., h);
           float flecks = smoothstep(.58,.96,sin(97.*stream + 6.*rush)*sin(83.*travel + seed));
           vec3 water = mix(vec3(.024,.32,.44),vec3(.33,.81,.84),.63*rush+.26*edge);
           float foam = .54*streak + .14*edge + (.17+.42*flecks+.24*spray)*crest + .65*mist;
           float spring = smoothstep(.0,.115,h);
           water = mix(vec3(.10,.29,.32),water,spring);
           foam *= spring;
           diffuseColor.rgb = mix(water,vec3(1.28,1.47,1.49),clamp(foam,0.,1.));
           diffuseColor.a *= smoothstep(.0,.045,h) * (1. - smoothstep(.73 + .12*spray, 1., h));`
        );
      };
      m.needsUpdate = true;
    });
    if (!reducedMotion) ticks.push(t => { island.position.y = base + 0.009 * Math.sin(0.56 * t + phase); });
  }
}

export async function mountRoomEffects(
  model: T.Object3D,
  loadFlow?: () => Promise<Uint8Array>,
  roomId?: string,
): Promise<RoomEffects | undefined> {
  const ticks: Tick[] = [];
  const now = new Date();
  const dialStart = (now.getHours() % 12) * 3600 + now.getMinutes() * 60
    + now.getSeconds() + now.getMilliseconds() / 1000;
  let drawn = false;
  const markDrawn = () => { drawn = true; };
  for (const setting of model.children) {
    for (const node of setting.children) {
      if (node.userData.spellwakeMotion === undefined) continue;
      ticks.push(animateProp(node, dialStart));
      node.traverse(part => {
        if (part instanceof T.Mesh) part.onBeforeRender = markDrawn;
      });
    }
  }
  if (roomId === "floating-islands") animateIslands(model, ticks, markDrawn);
  const flames = await mountRoomCandles(model, loadFlow);
  if (!ticks.length && !flames) return;
  for (const setting of model.children) {
    for (const flame of setting.children) {
      if (roomId === "vampire-study" && flame.name === "Candle flame") {
        const haze = glow(flame, 4.6, 0xff882a);
        const hot = glow(flame, 1.55, 0xffb43d);
        const phase = flame.position.x * 41;
        ticks.push(t => {
          const f = .76 + .11 * Math.sin(7.12 * t + phase) + .09 * Math.sin(13.6 * t - phase)
            + .04 * Math.cos(23 * t + phase);
          haze.value = .33 * f;
          hot.value = .44 * f;
        });
      }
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
