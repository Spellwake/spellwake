import * as THREE from "three";

// A camera-facing layer behind the glass. Its radius is measured against
// the shorter viewport axis so the flare fits even at maximum compression.
const vertexShader = /* glsl */ `
  varying vec2 point;
  void main() {
    point = position.xy;
    vec2 scale = vec2(projectionMatrix[0][0],projectionMatrix[1][1]);
    gl_Position = vec4(point*scale/max(scale.x,scale.y),.9999,1.);
  }
`;

const fragmentShader = /* glsl */ `
  varying vec2 point;
  uniform float passage, eruption, phase;
  const float tau = 6.2831853;

  float hash(vec2 p) {
    vec3 q = fract(p.xyx*vec3(.1031,.103,.0973));
    q += dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
  }
  float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f*f*(3.-2.*f);
    return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),
               mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);
  }
  float turbulence(vec2 p) {
    float sum = 0.;
    for (int i=0;i<4;i++) {
      sum = .52*sum + noise(p);
      p = mat2(.42,.26,-.26,.42)*p + 4.7;
    }
    return sum-.96;
  }
  // Stagger the sparks along independent radial paths. Use a whole
  // number of angular cells so streaks wrap across the polar seam.
  float sparks(float angle, float r, float time, float count) {
    float lane = angle*count/tau;
    float seed = hash(vec2(mod(floor(lane),count),count));
    float tip = fract(time*(.74+seed*.52)+seed*19.);
    float d = abs(fract(lane)-.5)*r;
    return exp(-d*10.-abs(r-tip)*(9.+32.*seed))*step(.48,seed);
  }

  float motes(vec2 p, float cells) {
    vec2 tile = floor(p*cells);
    vec2 d = fract(p*cells)-.22-.56*vec2(hash(tile),hash(tile+5.4));
    return step(.78,hash(tile-3.7))*exp(-116.*dot(d,d));
  }

  vec3 portal(float r, float a) {
    float spin = phase*(1.4+phase*6.) + 2.4*log(r+.12);
    float angle = a+spin;
    vec2 flow = vec2(cos(angle),sin(angle));
    float mist = turbulence(flow*vec2(17.,12.)+12.*r+phase*3.);
    float ridge = sin(4.*angle + 1.75*mist + .65*sin(3.*a));
    float lane = abs(ridge);
    float arc = exp(-6.*lane)+1.2*exp(-40.*lane);
    float corona = exp(-13.*abs(r-.50-.13*mist+.19*phase));
    float dust = sparks(angle,r,-phase*1.65,110.) + .45*sparks(angle,r,-phase,213.);
    float grain = turbulence(flow*62.+r*34.+phase*13.);
    float lint = exp(-29.*abs(sin(9.*angle+mist*2.+.27*grain)));
    float stars = motes(flow*r*(1.+.7*phase),19.) + .58*motes(flow*r,44.);
    float throat = exp(-55.*abs(r-.29+.072*phase+.026*mist));
    vec3 tint = mix(vec3(.35,.05,1.),vec3(.015,.72,1.),.5+.5*cos(angle*2.+mist));
    float light = (.25+arc*.55+corona*.84+lint*.53)*exp(2.45*mist+.67*grain-.55*r);
    light *= smoothstep(.09,.32,r);
    vec3 color = tint*light + vec3(.56,.86,1.)*(.97*dust+.28*light*light+stars*2.+.85*throat);
    float breach = exp(-68.*abs(phase-.73));
    color += vec3(.69,.95,1.)*breach*(exp(-44.*abs(point.y)) + 3.*exp(-3.*r));
    return color*passage;
  }

  vec3 inferno(float r, float a) {
    vec2 dir = point/max(r,.0001);
    float front = r-phase*1.84+.22;
    float smoke = turbulence(dir*24.+front*8.+point*10.);
    float fire = turbulence(dir*41.+front*13.+smoke*2.);
    float fine = turbulence(dir*114.+front*39.+fire*2.);
    float tongue = exp(-9.*max(0.,r-.48-.25*smoke-.14*fire-.08*fine));
    float flame = tongue*exp(2.3*smoke+fire+.81*fine)*1.53;
    float blast = exp(-34.*abs(front+.09*smoke));
    float sparksOut = sparks(a+.09*r,r,phase*1.55,91.) + .55*sparks(a,r,phase*1.4,185.);
    float crack = abs(sin(5.*a+.81*smoke+.32*fire+phase*3.));
    float lightning = exp(-29.*crack)*smoothstep(.22,.55,r);
    vec3 color = vec3(1.,.14,.015)*flame + vec3(1.,.67,.09)*flame*flame*.45;
    color += vec3(1.,.82,.42)*(blast+1.75*sparksOut+1.9*lightning);
    color += vec3(.96,.025,.11)*(.36+exp(-6.*crack))*exp(-6.*max(0.,r-.57));
    color += vec3(2.,.85,.21)*motes(point/(.55+phase),32.);
    return color*eruption;
  }
  void main() {
    float r = length(point);
    if (r >= 1.) discard;
    float a = atan(point.y,point.x);
    vec3 c = passage > 0. ? portal(r,a) : inferno(r,a);
    c = (1.-exp(-c))*(1.-smoothstep(.74,1.,r));
    float alpha = max(c.r,max(c.g,c.b));
    gl_FragColor = vec4(c/max(alpha,.001),alpha);
  }
`;

export function planarBurst() {
  const uniforms = { passage: { value: 0 }, eruption: { value: 0 }, phase: { value: 0 } };
  const geometry = new THREE.PlaneGeometry(2, 2);
  const material = new THREE.ShaderMaterial({
    vertexShader, fragmentShader, uniforms, transparent: true, depthWrite: false, toneMapped: false,
  });
  const mesh = new THREE.Mesh(geometry, material);
  mesh.name = "Planar burst";
  mesh.frustumCulled = false;
  mesh.visible = false;
  return { mesh, uniforms, dispose() { geometry.dispose(); material.dispose(); } };
}
