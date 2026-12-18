import * as THREE from "three";
import { sharedWebGLStudio, type Model3DSubject } from "@spellwake/stage-3d";
import { RoundedBoxGeometry } from "three/addons/geometries/RoundedBoxGeometry.js";
import { planarInlays } from "./planar-inlays";
import { planarLight } from "./planar-light";
import { planarBurst } from "./planar-burst";

export type PlanarOutcome = "planeswalk" | "chaos" | "blank";

// The two inscribed faces are opposite. A roll index only picks which of
// the four identical blank faces to show, never the outcome of a roll.
const turns = [
  new THREE.Euler(0, Math.PI / 2, 0), new THREE.Euler(-Math.PI / 2, 0, 0),
  new THREE.Euler(0, -Math.PI / 2, 0), new THREE.Euler(Math.PI / 2, 0, 0),
];
const front = new THREE.Euler();
const back = new THREE.Euler(0, Math.PI, 0);
const rest = new THREE.Quaternion().setFromEuler(new THREE.Euler(.31, -.4, -.065, "YXZ"));
const idle = new THREE.Quaternion().setFromEuler(new THREE.Euler(.4, -.53, -.085, "YXZ"));

export function planarLanding(outcome: PlanarOutcome | null, roll: number) {
  if (!outcome) return idle.clone();
  const face = outcome === "blank" ? turns[roll % 4]! : outcome === "chaos" ? back : front;
  return rest.clone().multiply(new THREE.Quaternion().setFromEuler(face));
}

const vertexShader = /* glsl */ `
  varying vec3 body, eye, surface, localEye, localNormal;
  void main() {
    body = position;
    localNormal = normal;
    vec4 p = modelViewMatrix * vec4(position, 1.);
    eye = -p.xyz;
    surface = normalMatrix * normal;
    localEye = eye * normalMatrix;
    gl_Position = projectionMatrix * p;
  }
`;

const fragmentShader = /* glsl */ `
  varying vec3 body, eye, surface, localEye, localNormal;
  uniform float charge, flare, drift, heat, impact;
  uniform mat3 current;
  uniform float seconds, stir, passage, eruption, phase;

  float hash(vec3 p) {
    p = fract(p * vec3(.1031,.1030,.0973));
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y)*p.z);
  }
  float cloud(vec3 p) {
    vec3 i = floor(p), f = fract(p);
    f = f*f*(3.-2.*f);
    vec3 dx=vec3(1,0,0), dy=dx.zxy, dz=dx.yzx;
    vec4 a = vec4(hash(i),hash(i+dx),hash(i+dy),hash(i+dx+dy));
    vec4 b = vec4(hash(i+dz),hash(i+dx+dz),hash(i+dy+dz),hash(i+1.));
    vec4 c = mix(a,b,f.z);
    vec2 d = mix(c.xy,c.zw,f.y);
    return mix(d.x,d.y,f.x);
  }
  float mist(vec3 p) {
    float v = .0, w = .52;
    for(int i=0;i<5;i++) {
      v += cloud(p)*w;
      p = p.yzx * 2.09 + vec3(5.7,3.2,1.4);
      w *= .49;
    }
    return v;
  }
  // Scatter stars in 3D, tilting the grid away from the cube's axes.
  float stars(vec3 p) {
    p = mat3(.8,0.,-.6, .36,.8,.48, .48,-.6,.64) * p;
    vec3 cell = floor(p);
    vec3 offset = vec3(hash(cell),hash(cell+3.7),hash(cell+8.1));
    vec3 d = fract(p) - .19 - .62*offset;
    float r2 = dot(d,d);
    return exp(-179.*r2) + .13*exp(-38.*r2);
  }
  uniform sampler2D inlays;
  uniform highp sampler3D radiance;
  uniform bool baked;

  // A wide overhead softbox and two narrow windows reflected by the glass.
  float windowLight(vec3 r, vec3 direction, float power) {
    return pow(max(0.,dot(r,normalize(direction))),power);
  }
  // The two channels store square-root encoded light scattered from
  // intersecting sheets. Lens the far side around a lightless core.
  vec3 eternities(vec3 ray, float travel) {
    float center = clamp(-dot(body,ray),0.,travel);
    vec3 closest = body + ray*center;
    float radius = length(closest);
    float horizon = .105 - .18*drift + .053*flare;
    vec3 direction = closest / max(radius,.0001);
    float pinch = dot(direction,vec3(.67,-.53,.52));
    horizon *= .72 + .58*pinch*pinch;
    float lens = exp(-3.6*abs(radius-horizon));
    vec3 tangent = cross(ray,closest);
    // Twist inner layers faster than the outer shell. Compute the
    // transform once per ray, outside the volume integration loop.
    float breath = sin(.86*seconds+radius*3.)-sin(radius*3.);
    float twist = .083*breath + (.23*stir+passage*(1.6+5.*phase))/(.55+radius);
    vec3 folded = closest*(cos(twist)-1.)+tangent*sin(twist);
    float squeeze = 1.+.044*breath+passage*.52-eruption*.13;
    vec3 origin = current*(body+folded)*squeeze;
    vec3 stepDir = current*ray*squeeze;
    vec3 curve = current*(tangent*1.24-closest*.75)*lens;
    float stride = travel/64.;
    vec2 energy = vec2(0.);
    for(int i=0; i<64; i++) {
      float t = (float(i)+.5)*stride;
      vec3 p = origin + stepDir*t + curve*smoothstep(-.6,.6,t-center);
      p += cross(vec3(.4,.75,-.3),p)*drift;
      vec2 light = texture(radiance,p*.5+.5).rg;
      energy += light*light;
    }
    energy *= stride*13.*(1.+.10*breath+.38*stir+.75*passage+.58*eruption);
    // A caustic tapers into a sliver of light at the vanishing point.
    float fold = dot(closest,vec3(.54,-.84,.18)) + .21*radius;
    float core = exp(-27.*radius);
    float streak = exp(-206.*abs(fold)-6.2*radius);
    streak += .32*exp(-233.*abs(dot(closest,vec3(.82,.48,-.39)))-8.*radius);
    energy *= smoothstep(.0,horizon+.27,radius);
    energy += (.31+flare)*vec2(.6,1.)*(core+streak) + .77*exp(-110.*radius);
    vec3 cold = vec3(.012,.56,1.42)*energy.r + vec3(1.13,.014,.89)*energy.g;
    vec3 hot = vec3(1.56,.46,.019)*energy.r + vec3(1.24,.036,.163)*energy.g;
    vec3 light = mix(cold,hot,heat);
    float peak = energy.r+energy.g;
    light += peak*peak*mix(vec3(.49,.79,1.),vec3(.93,.71,.16),heat);
    return vec3(.013,.009,.05) + 1.-exp(-light*light*8.8-light*.78);
  }

  vec3 proceduralLight(vec3 nearDust, vec3 deepDust) {
    deepDust += vec3(.12,.18,-.04)*drift;
    float knots = mist(deepDust*2.38+vec3(1.7,-.4,.25));
    float smoke = mist(nearDust*4.31+2.64*knots+drift*.31);
    float filament = mist(nearDust*11. + 3.05*smoke);
    float ribbon = dot(deepDust,vec3(-.55,.87,.51)) + .31*sin(2.6*deepDust.x+deepDust.z)
                  + 1.65*(knots-.5) + .4*(smoke-.5);
    float halo = exp(-3.45*abs(ribbon));
    float strand = exp(-19.*abs(ribbon+.23*(filament-.5)));
    float vapor = smoothstep(.23,.8,smoke+.21*filament-.1);
    vec3 ink = mix(vec3(.014,.022,.071),vec3(.108,.023,.046),heat);
    vec3 deep = mix(vec3(.295,.075,.46),vec3(.63,.061,.033),heat);
    vec3 mid = mix(vec3(.052,.43,.89),vec3(.97,.24,.027),heat);
    vec3 bright = mix(vec3(.29,.97,1.),vec3(1.,.81,.29),heat);
    vec3 color = ink + deep*(.12+.82*vapor)*smoothstep(.14,.74,knots);
    color += mix(deep,mid,smoothstep(.29,.55,smoke))*(.23+1.04*vapor)*halo;
    color += bright*(.37*halo+1.14*strand)*pow(vapor,1.66);
    return color;
  }

  vec3 nebula(vec3 ray) {
    vec3 exitWall = (1. - sign(ray)*body) / max(abs(ray),vec3(.00001));
    float travel = min(exitWall.x,min(exitWall.y,exitWall.z));
    vec3 nearDust = body + ray*min(.21,travel*.32);
    nearDust += vec3(.012*sin(seconds*.47),.017*sin(seconds*.33),0.);
    vec3 deepDust = current*(body + ray*min(.94,travel*.72));
    vec3 color = baked ? eternities(ray,travel) : proceduralLight(nearDust,deepDust);
    float points = stars(nearDust*14.3)+(.58+.23*sin(seconds*1.7+body.x*9.))*stars(deepDust*30.7);
    // Fade points where the bevel would stretch them into streaks.
    vec3 axis = abs(localNormal);
    return color + points*smoothstep(.93,.999,max(axis.x,max(axis.y,axis.z)))
          *mix(vec3(.82,.95,1.),vec3(1.,.65,.24),heat);
  }

  void main() {
    vec3 n = normalize(surface), v = normalize(eye);
    vec3 a = abs(body);
    vec2 uv = a.z >= max(a.x,a.y) ? vec2(sign(body.z)*body.x,body.y)
      : a.x > a.y ? body.zy : body.xz;
    vec2 q = abs(uv);
    float edge = max(q.x,q.y);
    vec3 r = reflect(-v,n);
    float grazing = pow(1.-clamp(dot(n,v),0.,1.), 3.);
    float key = windowLight(r,vec3(-.56,.76,.42),18.);
    float rim = windowLight(r,vec3(.86,.42,-.43),12.);
    float cool = windowLight(r,vec3(-.82,-.21,-.4),9.);
    float ceiling = smoothstep(.21,.47,r.y)*(1.-smoothstep(.51,.93,r.y));
    float glint = exp(-48.*abs(r.y-.4*r.x-.61));
    float band = smoothstep(-.42,.11,sin(6.*r.y-4.*r.x+1.72*r.z));
    float facing = max(0.,dot(n,normalize(vec3(-.42,.76,.55))));
    vec3 reflection = vec3(.92,.95,1.)*(key*.31 + .094*ceiling + .23*glint)
                    + vec3(.31,.74,1.)*(cool*.38+rim*.42);
    vec3 ray = refract(-normalize(localEye),normalize(localNormal),baked ? .954 : .73);
    vec3 col = nebula(ray) * (.69 + .44*facing);
    // Leave a pocket of darkness behind each gold glyph.
    col *= 1.-.74*smoothstep(.84,1.,a.z)*(1.-smoothstep(.34,.86,length(body.xy)));
    col += reflection*(.45+grazing) + vec3(.15,.24,.38)*grazing;
    // Reflected light on the rounded crystal roll-off.
    float bevel = smoothstep(.84,.955,edge);
    vec3 edgeColor = mix(vec3(.126,.31,.59),vec3(.72,.17,.032),heat);
    col += bevel*(edgeColor*(.19+.26*band) + .74*reflection);
    float caustic = exp(-83.*abs(edge-.887))*(.15+.85*band);
    col += caustic*mix(vec3(.16,.34,.69),vec3(.78,.25,.07),heat)*(.19+.63*key+.22*facing);
    col += vec3(.91,.93,1.)*(.18*key+.31*rim+.14*cool)*bevel;
    // The travelling wave reveals the result after the special resolves.
    float distortion = cloud(body*6.1 - vec3(0.,impact*2.7,0.))-.5;
    float wave = exp(-12.*abs(length(uv)+(.04+.29*heat)*distortion - 1.36*impact));
    vec3 light = mix(vec3(.19,.74,1.),vec3(1.,.26,.018),heat);
    col += light*(charge*.24*(.5+.5*band)+flare*(.11+wave)+stir*(.15+.32*bevel));
    if (passage > 0.) {
      float radius = length(uv);
      float spiral = atan(uv.y,uv.x)+2.45*log(radius+.14)+phase*(1.4+6.*phase);
      float thread = abs(sin(spiral*4.+distortion*.85));
      float stream = exp(-8.*thread)+exp(-32.*thread);
      vec3 aurora = mix(vec3(.23,.08,.88),vec3(.08,.81,1.),.5+.5*cos(spiral*2.));
      col += passage*(aurora*(.14+stream*.7+.32*bevel)+.16*stream);
    }
    if (eruption > 0.) {
      vec3 rock = body*3.7 + vec3(0.,-phase*2.,phase*.4);
      float fault = abs(mist(rock)+.13*distortion-.49);
      float molten = exp(-13.*fault);
      float fissure = exp(-95.*fault);
      float front = exp(-11.*abs(length(uv)-phase*1.92+.27+.22*distortion));
      col += eruption*(vec3(1.,.15,.018)*(.72*molten+.31*bevel)
           + vec3(1.,.71,.21)*(fissure+.69*front));
    }
    if (a.z > .9999 && edge < .81) {
      float grain = hash(vec3(floor(uv*462.),.43))-.5;
      vec3 metal = mix(vec3(.33,.142,.057),vec3(.97,.716,.34),
                       clamp(.24+.4*band+.37*facing+grain*.09,0.,1.));
      metal += vec3(1.,.95,.76)*(.39*ceiling+.38*glint+key+.56*rim);
      vec2 stamp = vec2((uv.x+1.)*.25 + (body.z < 0. ? .5 : 0.), .5-.5*uv.y);
      vec3 mask = texture2D(inlays,stamp).rgb;
      vec3 upper = texture2D(inlays,stamp+vec2(.0025,.005)).rgb;
      vec3 lower = texture2D(inlays,stamp-vec2(.0025,.005)).rgb;
      float slope = upper.r-lower.r;
      float cut = max(mask.b,lower.b);
      col *= 1.-.91*cut;
      col += light*(.094+flare*.56)*max(0.,mask.b-mask.g);
      col = mix(col,metal*(.55+.38*slope),mask.g);
      float sweep = dot(uv,vec2(.6,.83)) + .57*r.x + .7*r.y + .91;
      float shine = .5 + .5*sin(7.8*sweep);
      vec3 inlay = mix(vec3(.74,.35,.086),vec3(1.,.901,.58),.24+.76*shine);
      inlay += vec3(1.,.94,.86)*(.09+.32*exp(-41.*pow(abs(sweep-.45),2.))+.46*key);
      inlay += .055*grain + .31*slope + light*flare*.41;
      inlay = mix(inlay,vec3(.82,1.,1.),passage*.84);
      inlay += eruption*vec3(.18,.25,.38);
      // Resolve the narrowest engraved strokes even in the HUD mip levels.
      col = mix(col,inlay,smoothstep(.025,.91,mask.r));
    }
    gl_FragColor = sRGBTransferEOTF(vec4(clamp(col,0.,1.),1.));
    #include <colorspace_fragment>
  }
`;

export function planarRollMs(outcome: PlanarOutcome | null) {
  return outcome === "planeswalk" ? 2100 : outcome === "chaos" ? 1830 : 920;
}
const radius = .15;
const floorNormal = new THREE.Vector3(0, 1, 0).applyQuaternion(rest);

// Height of a rounded cube above its contact plane in any orientation.
function supportHeight(rotation: THREE.Quaternion, local: THREE.Vector3, inverse: THREE.Quaternion) {
  local.copy(floorNormal).applyQuaternion(inverse.copy(rotation).invert());
  return radius + (1 - radius) * (Math.abs(local.x) + Math.abs(local.y) + Math.abs(local.z));
}

function flight(t: number, start: number, end: number) {
  const u = THREE.MathUtils.clamp((t - start) / (end - start), 0, 1);
  return 4 * u * (1 - u);
}

export function createPlanarDie(outcome: PlanarOutcome | null, roll: number) {
  const inlays = planarInlays();
  const burst = planarBurst();
  let disposed = false;
  const uniforms = {
    ...burst.uniforms,
    current: { value: new THREE.Matrix3() }, seconds: { value: 0 }, stir: { value: 0 },
    inlays: { value: inlays },
    radiance: { value: null as THREE.Data3DTexture | null },
    baked: { value: false },
    charge: { value: 0 }, flare: { value: 0 }, drift: { value: 0 }, impact: { value: 1 },
    heat: { value: outcome === "chaos" ? 1 : 0 },
  };
  const ready = planarLight().then(texture => {
    if (disposed) {
      texture?.dispose();
      return;
    }
    uniforms.radiance.value = texture;
    uniforms.baked.value = !!texture;
  });
  const geometry = new RoundedBoxGeometry(2, 2, 2, 6, radius);
  const material = new THREE.ShaderMaterial({ vertexShader, fragmentShader, uniforms, toneMapped: false });
  const object = new THREE.Mesh(geometry, material);
  object.name = "Planar die";
  object.add(burst.mesh);
  const start = planarLanding(outcome, roll);
  const origin = new THREE.Vector3();
  const local = new THREE.Vector3();
  let landing = start.clone(), initialHeat = uniforms.heat.value, initialScale = 1;
  const spin = new THREE.Quaternion(), axis = new THREE.Vector3(.84, .51, .2).normalize();
  const forward = new THREE.Vector3(0, 0, 1);
  const slowAxis = new THREE.Vector3(.45, .79, -.38).normalize();
  const lag = new THREE.Quaternion(), rotation = new THREE.Quaternion();
  const flow = new THREE.Matrix4();
  const reduced = typeof window === "undefined" ? null : window.matchMedia("(prefers-reduced-motion: reduce)");
  object.quaternion.copy(start);

  // Let the glass lead and the interior catch up. Read the actual orbit
  // quaternion so the inertia also follows a drag past the canvas edge.
  function advance(seconds: number, dt: number) {
    const pivot = object.parent?.quaternion;
    const time = reduced?.matches ? 0 : seconds;
    uniforms.seconds.value = time;
    rotation.identity();
    if (pivot) {
      lag.slerp(pivot, reduced?.matches ? 1 : 1-Math.exp(-5*dt));
      rotation.copy(object.quaternion).invert().multiply(spin.copy(lag).invert())
        .multiply(pivot).multiply(object.quaternion);
    }
    uniforms.stir.value = Math.min(1, 2.3*Math.sqrt(Math.max(0, 1-rotation.w*rotation.w)));
    rotation.premultiply(spin.setFromAxisAngle(slowAxis, time*.102 + .075*Math.sin(time*.59)));
    uniforms.current.value.setFromMatrix4(flow.makeRotationFromQuaternion(rotation));
  }

  function rollTo(next: PlanarOutcome | null, index: number) {
    start.copy(object.quaternion);
    origin.copy(object.position);
    initialHeat = uniforms.heat.value;
    initialScale = object.scale.x;
    landing = planarLanding(next, index);
    outcome = next;
    axis.set(.83, index % 2 ? .51 : -.54, .23).normalize();
  }

  function pose(progress: number) {
    const special = outcome === "planeswalk" || outcome === "chaos";
    const duration = planarRollMs(outcome);
    const t = THREE.MathUtils.clamp(progress*duration/920, 0, 1);
    const smooth = THREE.MathUtils.smoothstep;
    const phase = special ? THREE.MathUtils.clamp((progress-.32)/.68, 0, 1) : 0;
    const passage = outcome === "planeswalk" ? smooth(phase,0,.45)*(1-smooth(phase,.71,.97)) : 0;
    const eruption = outcome === "chaos" ? smooth(phase,.02,.27)*(1-smooth(phase,.43,.97)) : 0;
    uniforms.passage.value = passage;
    uniforms.eruption.value = eruption;
    uniforms.phase.value = phase;
    burst.mesh.visible = passage + eruption > 0;
    const leap = flight(t, 0, .53);
    const bounce = flight(t, .53, .81);
    const settle = flight(t, .81, 1);
    const turn = t < .53 ? .8 * t / .53 : 1 - .2 * (1 - Math.min(1, (t - .53) / .28)) ** 2;
    const impact = THREE.MathUtils.clamp((progress - .72) / .28, 0, 1);
    object.quaternion.slerpQuaternions(start, landing, turn)
      .premultiply(spin.setFromAxisAngle(axis, turn * Math.PI * 4 + settle * .084));
    // Follow most of the vertical travel with the camera in this tight crop.
    // The retreat in Z keeps the highest spinning corners inside the frame.
    const arc = leap + .28 * bounce + .055 * settle;
    const lift = outcome ? Math.max(0, supportHeight(object.quaternion, local, spin) - 1) * Math.min(1, t * 12) : 0;
    object.position.copy(origin).multiplyScalar(1 - turn);
    object.position.x += axis.y * (.29 * leap - .1 * bounce);
    object.position.y += .24 * arc + .14 * lift;
    object.position.z -= .96 * arc + .88 * lift;
    let scale = THREE.MathUtils.lerp(initialScale,1,turn);
    if (passage > 0) {
      // Accelerate around the view axis, vanish into the aperture, then
      // return facing the player as the light passes through the glyph.
      const winding = smooth(phase*phase,0,.69);
      object.quaternion.premultiply(spin.setFromAxisAngle(forward,-4*Math.PI*winding));
      scale *= 1 - (.19*smooth(phase,0,.27) + .64*smooth(phase,.36,.74))*(1-smooth(phase,.735,.94));
    } else if (eruption > 0) {
      const recoil = eruption*Math.exp(-4*Math.max(0,phase-.28));
      object.quaternion.premultiply(spin.setFromAxisAngle(forward,.14*recoil*Math.sin(29*phase)));
      object.position.x += .075*recoil*Math.sin(45*phase);
      object.position.y += .085*recoil*Math.cos(61*phase);
      scale *= 1-.25*eruption+.09*flight(phase,.28,.48);
    }
    object.scale.setScalar(scale);
    uniforms.charge.value = .65 * leap + .29 * bounce;
    uniforms.impact.value = impact;
    uniforms.flare.value = flight(impact, 0, 1) * (outcome === "blank" ? .12 : 1);
    uniforms.drift.value = .49 * Math.sin(Math.PI * turn);
    uniforms.heat.value = THREE.MathUtils.lerp(initialHeat, outcome === "chaos" ? 1 : 0, turn);
  }

  const subject: Model3DSubject = {
    object,
    update(elapsed, _pointer, dt) { advance(elapsed, dt); },
    configureCamera(camera, w, h) {
      camera.fov = 29;
      camera.aspect = w / h;
      camera.position.set(0, 0, 6.92 / Math.min(1, camera.aspect));
      camera.lookAt(0, 0, 0);
      camera.updateProjectionMatrix();
    },
    dispose() {
      disposed = true;
      burst.dispose();
      uniforms.radiance.value?.dispose();
      inlays?.dispose();
      geometry.dispose();
      material.dispose();
    },
  };
  return { ...subject, object, rollTo, pose, ready, advance };
}

// Only the interior moves at rest. Limit the small HUD preview to 20 Hz
// between rolls and suspend it offscreen or when motion is disabled.
export function mountPlanarDie(canvas: HTMLCanvasElement, id: string) {
  const die = createPlanarDie(null, 0);
  const scene = new THREE.Scene().add(die.object);
  const camera = new THREE.PerspectiveCamera();
  die.configureCamera!(camera, 1, 1);
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
  let previous: PlanarOutcome | null | undefined;
  let index = -1, started = 0, awake = false, loaded = false, disposed = false;
  let visible = true, fast = false, last = 0, seconds = 0;
  const observer = new IntersectionObserver(([entry]) => {
    visible = !!entry?.isIntersecting;
    if (visible) sharedWebGLStudio.wake();
  });
  observer.observe(canvas);
  const motionChanged = () => {
    if (reduced.matches) started = -Infinity;
    awake = true;
    sharedWebGLStudio.wake();
  };
  reduced.addEventListener("change", motionChanged);
  void die.ready.then(() => {
    if (disposed) return;
    loaded = true;
    if (awake) sharedWebGLStudio.wake();
  });
  const unregister = sharedWebGLStudio.registerLive({
    id,
    isActive: () => loaded && visible && (awake || (!fast && !reduced.matches)),
    render(_, now) {
      if (!awake && now-last < 49) return;
      const dt = Math.min(.1, Math.max(0,(now-last)/1000));
      last = now;
      const still = fast || reduced.matches;
      if (!still) seconds += dt;
      const progress = still ? 1 : Math.min(1, (now - started) / planarRollMs(previous ?? null));
      if (awake) die.pose(progress);
      die.advance(seconds,dt);
      sharedWebGLStudio.renderAndBlit(scene, camera, canvas, 96, 96, sharedWebGLStudio.previewDpr());
      awake = progress < 1;
    },
  });
  return {
    update(outcome: PlanarOutcome | null, roll: number, instant: boolean) {
      const changed = previous !== outcome || index !== roll;
      if (!changed && instant === fast) return;
      fast = instant;
      const animate = changed && previous !== undefined && outcome !== null && !fast && !reduced.matches;
      die.rollTo(outcome, roll);
      started = animate ? performance.now() : -Infinity;
      previous = outcome;
      index = roll;
      awake = true;
      sharedWebGLStudio.wake();
    },
    dispose() {
      disposed = true;
      observer.disconnect();
      reduced.removeEventListener("change", motionChanged);
      unregister();
      die.dispose();
    },
  };
}
