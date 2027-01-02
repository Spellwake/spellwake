import * as T from "three";
import {
  V,
  M,
  Y,
  Z,
  rot,
  pivot,
  gate,
  model,
  shadow,
  companion,
  loadParts,
} from "./companion";
import { bump, petActions } from "./pet-motion";
const { duration, beats } = petActions.vesper;
const timing = `
 uniform float time,age;
 float hash(vec3 p){p=fract(p*vec3(.1031,.103,.0973));p+=dot(p,p.yzx+33.33);return fract((p.x+p.y)*p.z);}
 float diss(vec3 p){
  float wave=clamp(.62*length(p.xy)+.055*sin(17.*p.x+5.*p.y)+.042*cos(24.*p.y),0.,1.);
  return smoothstep(.34,.82,age-(1.-wave)*.5)*(1.-smoothstep(1.84,2.38,age-wave*.68));
 }
 vec3 bow(vec3 p,float id){
  if(id>1.5&&id<5.5){
   float u=abs(p.x)-.081;
   p.z+=.16*u*u*sin(time*3.1-1.75*u+1.11*p.y);
   p.y+=.055*u*sin(time*3.1-u);
   if(id>3.5)p.x+=.136*pow(max(0.,-p.y-.591),2.)*sin(time*4.+p.y*4.);
  }
  return p;
 }
`;
export const vesper = companion({
  name: "Vesper",
  azimuth: 0.187,
  elevation: 0.214,
  scale: 0.79,
  pick: [1.34, 1.15, 1.07, 0.58],
  async load(base) {
    const data = await loadParts(base, "vesper", 170765, 316398, 7);
    return {
      dispose: data.dispose,
      create(table) {
        const scene = new T.Group();
        const group = new T.Group();
        scene.add(group);
        const uniforms = {
          time: { value: 0 },
          age: { value: -1 },
          pixels: { value: 500 },
        };
        const surface = new T.MeshStandardMaterial({
          vertexColors: true,
          transparent: true,
          side: T.DoubleSide,
          depthWrite: false,
          roughness: 0.49,
          envMapIntensity: 0.27,
        });
        surface.forceSinglePass = true;
        surface.onBeforeCompile = (s) => {
          Object.assign(s.uniforms, uniforms);
          s.vertexShader =
            timing +
            "attribute vec3 props,baked; varying vec3 p,B,F;\n" +
            s.vertexShader.replace(
              "#include <begin_vertex>",
              `#include <begin_vertex>
 p=position;F=props;B=baked;transformed=bow(p,F.z);`,
            );
          s.fragmentShader =
            timing +
            "varying vec3 p,B,F;\n" +
            s.fragmentShader.replace(
              "#include <opaque_fragment>",
              `
 float u=diss(p);
 float fleck=hash(floor(p*156.));
 if(u>.018&&u>fleck)discard;
 float g=smoothstep(.03,.61,u)*(1.-smoothstep(.61,1.,u));
 float rim=pow(1.-abs(dot(normal,normalize(vViewPosition))),2.);
 vec3 c=diffuseColor.rgb;
 outgoingLight*=.52+.43*B.x;
 if(F.z>1.5&&F.z<5.5){
   float sh=.5+.5*sin(8.*p.y+3.*abs(p.x)+7.*rim+time*2.2);
   float turn=dot(normal,normalize(vViewPosition));
   float shift=.5+.5*cos(12.*turn+.87*time+abs(p.x)*4.-p.y*3.);
   vec3 iridescence=mix(vec3(.093,.024,.269),vec3(.014,.185,.205),shift);
   outgoingLight=mix(outgoingLight,c,.47)*(.58+.28*fleck);
   outgoingLight+=iridescence*(.34+.66*sh)*(.31+.67*rim+min(.35,c.b));
   outgoingLight+=c*(F.x*1.12+.105+sh*.14)+vec3(.061,.15,.31)*rim+.029*sh*vec3(.21,1.,.87);
   diffuseColor.a=clamp(.77+.65*F.x+.19*rim,0.,1.);
 }else outgoingLight=outgoingLight*.69+c*F.x;
 outgoingLight+=mix(vec3(.13,.88,.86),vec3(.79,.43,1.),fleck)*g*1.9;
 #include <opaque_fragment>`,
            );
        };
        const velvet = surface.clone();
        velvet.onBeforeCompile = surface.onBeforeCompile;
        velvet.transparent = false;
        velvet.depthWrite = true;
        const { parts, set, buf } = model(group, data, (i) =>
          i === 1 || i > 5 ? velvet : surface,
        );
        for (let i = 1; i <= 7; i++)
          parts[i - 1]!.renderOrder = i === 1 ? 5 : i >= 4 ? 1 : 2;
        // Sample the actual scaled wings and setae. At each end of the action the dust follows the rig.
        const seed = (i: number) =>
          (((Math.sin(i * 141.37 + 0.173) * 7132.82) % 1) + 1) % 1;
        const bind = Array.from({ length: 8 }, M);
        const geo = new T.BufferGeometry();
        const points = [],
          color = [],
          props = [];
        for (let i = 0; i < 11020; i++) {
          const j = Math.floor((seed(i) * buf.length) / 15) * 15;
          const a = buf;
          points.push(a[j]!, a[j + 1]!, a[j + 2]!);
          color.push(a[j + 6]!, a[j + 7]!, a[j + 8]!);
          props.push(a[j + 11]!, seed(i + 577), seed(i + 4627));
        }
        for (const [n, b] of [
          ["position", points],
          ["pigment", color],
          ["props", props],
        ] as const)
          geo.setAttribute(n, new T.Float32BufferAttribute(b, 3));
        const dust = new T.Points(
          geo,
          new T.ShaderMaterial({
            transparent: true,
            depthWrite: false,
            blending: T.AdditiveBlending,
            uniforms: { ...uniforms, binds: { value: bind } },
            vertexShader:
              timing +
              `
 attribute vec3 pigment,props;
 varying vec3 light;varying float power;uniform mat4 binds[8];uniform float pixels;
 void main(){
 float k=props.y,h=props.z;
 vec3 q=(binds[int(props.x+.1)]*vec4(bow(position,props.x),1.)).xyz;
 float s=diss(position);
 float a=atan(q.y,q.x)+s*(.53+.36*k+age*1.74+2.73*h);
 float d=length(q.xy);
 vec3 target=vec3(cos(a),sin(a),0.)*(.14+1.25*sqrt(h));
 target+=vec3(.172*sin(6.*age+k*41.),.153*sin(2.*age+41.*h),1.42*(k-.5));
 q=mix(q,target,s);
 float twinkle=pow(.5+.5*sin(time*(4.+6.*k)+387.*h),3.);
 float idle=step(.99,k)*(.1+.48*twinkle);
 power=mix(idle,.052+.65*twinkle,s);
 light=mix(vec3(.119,.91,.95),vec3(1.,.56,.16),step(.773,h))+.44*pigment;
 vec4 mv=modelViewMatrix*vec4(q,1.);
 gl_Position=projectionMatrix*mv;
 gl_PointSize=power<.001?0.:max(mix(1.4,4.,step(.91,k)),length(modelMatrix[0].xyz)*pixels*projectionMatrix[1][1]*mix(.013,.067,pow(k,8.))/-mv.z);
 }`,
            fragmentShader: `varying vec3 light;varying float power;void main(){
 vec2 p=gl_PointCoord-.5;
 float f=exp(-dot(p,p)*127.)+.14*exp(-dot(p,p)*15.);
 f+=.26*exp(-abs(p.x*p.y)*180.)*(1.-smoothstep(.1,.47,length(p)));
 gl_FragColor=vec4(light*2.65,f*power);}`,
          }),
        );
        dust.renderOrder = 8;
        dust.frustumCulled = false;
        group.add(dust);
        const halo = shadow(scene, 0x47bde7),
          glow = new T.PointLight(0x16bee6, 0.51, 2.86);
        if (!table) scene.add(glow);
        dust.onBeforeRender = (r) => {
          uniforms.pixels.value = r.getCurrentViewport(viewport).w;
        };
        const viewport = new T.Vector4();
        return {
          scene,
          duration,
          framing: (a) => [4.03 + 0.596 * gate(a, 0, 0.704, 2.4, 3.5), 1.539],
          draw(t, a) {
            uniforms.time.value = t;
            uniforms.age.value = a;
            const veil = gate(a, 0.19, 1.37, 1.94, 3.52);
            const breathe =
              0.72 * Math.cos(t * 1.519) + 0.28 * Math.cos(t * 3.04 + 0.037);
            // Clap the wings twice, ride up on each stroke, and come apart at the
            // top. Once whole, three quick beats shake the last dust loose.
            const clap =
              0.62 * bump(a, 0, beats.beat, 0.25) +
              0.74 * bump(a, 0.25, beats.beatAgain, 0.5) +
              0.52 * bump(a, 2.95, beats.shake, 3.15) +
              0.32 * bump(a, 3.15, 3.22, 3.29) +
              0.18 * bump(a, 3.29, 3.36, 3.44);
            const rise =
              -0.05 * bump(a, 0, 0.09, 0.2) +
              0.09 * bump(a, 0.12, 0.27, 0.45) +
              0.16 * bump(a, 0.36, 0.62, 1.5) +
              0.06 * bump(a, 3, 3.2, duration);
            const still = 1 - gate(a, 0, 0.12, 3.1, duration);
            const flutter =
              0.211 *
              Math.sin(12 * t) *
              Math.exp(-((((t % 8) - 4.8) / 0.636) ** 2)) *
              still;
            group.position.set(
              0.129 * Math.sin(t * 0.87),
              1.701 + 0.097 * Math.sin(t * 2.09) + rise,
              0.081 * Math.cos(t * 1.25),
            );
            group.rotation.set(
              -0.23 + 0.08 * Math.sin(t * 1.3) - 0.5 * rise,
              0.197 * Math.sin(t * 1.28) + 0.143 * veil,
              0.083 * Math.sin(t * 2.06),
            );
            glow.position.copy(group.position);
            glow.intensity = 0.029 + veil * 0.07;
            halo(group.position.x, 0, 1.59, 1.19, 0.16 + 0.17 * veil);
            for (const s of [-1, 1]) {
              const side = s === 1;
              const angle =
                0.456 -
                0.415 * breathe * (0.35 + 0.65 * still) +
                flutter +
                clap -
                0.235 * gate(a, 0.03, 0.328, 2.75, 3.3);
              set(
                side ? 2 : 3,
                pivot(
                  V(s * 0.081, 0.142, 0),
                  rot(Y, s * angle).multiply(
                    rot(Z, s * (0.042 * Math.sin(t * 1.7))),
                  ),
                ),
              );
              set(
                side ? 4 : 5,
                pivot(
                  V(s * 0.081, 0.017, 0),
                  rot(
                    Y,
                    s * (angle * 0.83 - 0.14 * clap + 0.069 * Math.sin(t * 2.973)),
                  ).multiply(rot(Z, s * 0.066 * Math.sin(t * 1.89))),
                ),
              );
              set(
                side ? 6 : 7,
                pivot(
                  V(s * 0.058, 0.345, 0.147),
                  rot(Z, s * (0.084 * Math.sin(2.37 * t + s) + flutter * 0.42 - 0.12 * clap)),
                ),
              );
            }
            for (let i = 1; i <= 7; i++) bind[i]!.copy(parts[i - 1]!.matrix);
          },
        };
      },
    };
  },
});
