import * as T from "three";
import {
  V,
  rot,
  X,
  Y,
  Z,
  shift,
  model,
  shadow,
  surface,
  gate,
  petLights,
  loadParts,
  companion,
  smooth,
} from "./companion";
import { arc, petActions, ring } from "./pet-motion";
const { duration, beats } = petActions.opal;
export const opal = companion({
  name: "Opal",
  azimuth: 0.524,
  elevation: 0.244,
  scale: 1.08,
  pick: [0.974, 1.08, 1.03, 1.05],
  async load(base) {
    const data = await loadParts(base, "opal", 116910, 221104, 16);
    return {
      dispose: data.dispose,
      create(table) {
        const scene = new T.Group();
        const innerCamera = new T.PerspectiveCamera(29, 1, 0.04, 24);
        const side = table ? 128 : 512;
        const contents = new T.Scene();
        contents.add(...petLights());
        contents.background = new T.Color(0.006, 0.084, 0.101);
        const target = new T.WebGLRenderTarget(side, side, {
          type: T.UnsignedByteType,
          samples: 0,
        });
        const uniforms = {
          textureIn: { value: target.texture },
          project: { value: new T.Matrix4() },
          observer: { value: V() },
          localView: { value: new T.Matrix3() },
          squeeze: { value: 0 },
          sway: { value: 0 },
          tm: { value: 0 },
          pulse: { value: 0 },
        };
        const gel = new T.ShaderMaterial({
          uniforms,
          vertexShader: `
 varying vec3 P,N,W;
 uniform float squeeze,sway,tm;uniform mat4 project;varying vec4 samplePos;
 vec3 shape(vec3 p){
  float h=p.y/1.76;
  float ax=1.-squeeze*(.32+.34*sin(3.14159*h));
  p.xz*=ax;
  p.x+=h*sway;
  p.y*=1.+squeeze+.042*sin(3.6*p.x+tm*3.+p.z)*sway;
  p.z+=.033*sin(tm*1.8+p.x*3.+p.y*4.)*h;
  return p;
 }
 void main(){
 P=position;
 vec3 u=normalize(cross(normal,vec3(.68,.56,.49))),v=cross(normal,u);
 W=shape(P);
 N=normalize(cross(shape(P+u*.005)-W,shape(P+v*.005)-W));
 samplePos=project*vec4(W,1.); gl_Position=projectionMatrix*modelViewMatrix*vec4(W,1.);
 }`,
          fragmentShader: `
 varying vec3 P,N,W;uniform vec3 observer;uniform mat3 localView;varying vec4 samplePos;uniform sampler2D textureIn;
 uniform float pulse,tm;
 float peak(float v,float w){return exp(-v*v/(w*w));}
 float glint(vec3 r,vec3 d,float w){return pow(max(0.,dot(r,normalize(d))),w);}
 void main(){
 vec3 eye=normalize(observer-W);
 vec3 n=normalize(N);
 float y=P.y;
 vec3 r=reflect(-eye,n);
 vec2 bend=(localView*n).xy;
 float edge=pow(1.-clamp(dot(eye,n),0.,1.),2.);
 vec2 uv=samplePos.xy/samplePos.w*.5+.5;
 vec2 k=uv-bend*(.025+.019*edge);
 vec3 inner=texture2D(textureIn,k).rgb;
 inner.r=texture2D(textureIn,k+.002*bend).r;
 inner.b=texture2D(textureIn,k-.002*bend).b;
 vec3 tea=mix(vec3(.023,.19,.36),vec3(.025,.72,.45),smoothstep(0.,1.63,y));
 float warp=sin(7.*W.x+4.*W.z+3.*W.y+tm*.8)+sin(7.*W.z-2.*W.x+3.*W.y-tm*.7);
 float vein=peak(warp,.113);
 float meniscus=peak(y-.116,.047)+.37*peak(y-.22,.041);
 float glow=.041+.104*(1.+warp*.35)+.42*meniscus+.11*pulse;
 vec3 c=inner*vec3(1.06,1.13,1.08)+tea*glow*.87;
 c+=vec3(.014,.215,.157)*peak(y-.093,.062)*(1.+warp*.32);
 c+=tea*(.27*pow(1.-abs(n.y),4.)*edge+.59*edge+.34*vein*edge);
 c=mix(c,vec3(.027,.219,.281)+.6*tea,edge*.38);
 float s=3.1*glint(r,vec3(-.55,.69,.63),145.)+1.47*glint(r,vec3(.8,.55,-.24),244.);
 s+=.19*glint(r,vec3(-.55,.73,.66),7.);
 s+=1.75*glint(r,vec3(-.21,.72,.664),365.)+.72*glint(r,vec3(-.71,.52,.32),83.);
 float film=dot(n,eye)*12.+warp*.42+1.3*y;
 vec3 nacre=.5+.5*cos(film+vec3(0.,2.09,4.18));
 c+=nacre*(.015+.29*edge)*(.53+.47*vein);
 float web=peak(sin(7.*W.x+4.*W.z+warp*.49+tm*.5)+.54*cos(6.*W.z+5.*W.y-tm*.77),.14);
 c+=vec3(.034,.26,.20)*web*(.23+.61*pulse)*(1.-smoothstep(.05,.67,y));
 c+=vec3(.76,1.,.96)*s;
 c+=vec3(.19,.85,1.)*(.45*edge+.25*glint(r,vec3(-.27,.53,-.85),11.));
 c+=vec3(.22,.95,1.)*.18*peak(r.y-.34,.033)*smoothstep(.2,.71,r.z);
 c+=vec3(.59,1.,.74)*.109*peak(y-1.702,.032)*(.42+.58*max(0.,n.y));
 c+=vec3(.056,.071,.233)*(1.-smoothstep(.1,.94,y))*(.44+edge);
 c+=vec3(.01,.13,.07)*pulse*peak(y-.81-.68*sin(tm*6.),.315);
 gl_FragColor=vec4(c,1.);
 #include <tonemapping_fragment>
 #include <colorspace_fragment>
 }`,
        });
        const inside = surface(`
 if(F.z>2.5)outgoingLight=diffuseColor.rgb*.47+outgoingLight*vec3(1.2,.893,.44);
 if(F.z<1.5)outgoingLight=diffuseColor.rgb*.24+outgoingLight*vec3(.315,.303,.259);
 `);
        const bubble = new T.ShaderMaterial({
          transparent: true,
          depthWrite: false,
          vertexShader: `varying vec3 N;varying vec3 W;void main(){N=normal;W=(modelMatrix*vec4(position,1.)).xyz;gl_Position=projectionMatrix*viewMatrix*vec4(W,1.);}`,
          fragmentShader: `varying vec3 N,W;void main(){
 vec3 n=normalize(N);
 float edge=1.-max(0.,dot(n,normalize(cameraPosition-W)));
 float s=pow(max(0.,dot(n,normalize(vec3(-.17,.59,.82)))),29.);
 gl_FragColor=vec4(vec3(.26,.95,.87)*edge+vec3(2.)*s,min(1.,.24+.66*edge+.86*s));}`,
        });
        const { parts, set } = model(contents, data, (i) =>
          i === 16 ? gel : i >= 10 ? bubble : inside,
        );
        const shell = parts[15]!;
        scene.add(shell);
        set(16, shift(0, 0, 0));
        // Project the treasure from the viewer's direction into the gel in local coordinates.
        // Keep this pass independent of the shared preview atlas and of other seats.
        const focus = V(0, 0.9, 0);
        const lastRenderedEye = V(Infinity, Infinity, Infinity);
        let lastRenderedT = -Infinity;
        let lastDrawT = 0;
        let lastDrawFlaring = false;
        let innerDirty = true;
        shell.onBeforeRender = (renderer, host, camera) => {
          const eye = uniforms.observer.value;
          camera.getWorldPosition(eye);
          shell.worldToLocal(eye);
          if (
            !innerDirty &&
            contents.environment === host.environment &&
            eye.distanceToSquared(lastRenderedEye) < 1e-4
          ) {
            return;
          }
          innerDirty = false;
          lastRenderedT = lastDrawT;
          lastRenderedEye.copy(eye);
          innerCamera.position
            .copy(eye)
            .sub(focus)
            .normalize()
            .multiplyScalar(7)
            .add(focus);
          innerCamera.lookAt(focus);
          innerCamera.updateMatrixWorld();
          uniforms.project.value.multiplyMatrices(
            innerCamera.projectionMatrix,
            innerCamera.matrixWorldInverse,
          );
          uniforms.localView.value.setFromMatrix4(
            innerCamera.matrixWorldInverse,
          );
          contents.environment = host.environment;
          const previous = renderer.getRenderTarget();
          const clear = renderer.autoClear;
          const scissorTest = renderer.getScissorTest();
          try {
            renderer.setScissorTest(false);
            renderer.setRenderTarget(target);
            renderer.autoClear = true;
            renderer.render(contents, innerCamera);
          } finally {
            renderer.setRenderTarget(previous);
            renderer.setScissorTest(scissorTest);
            renderer.autoClear = clear;
          }
        };
        const contact = shadow(scene),
          light = shadow(scene, 0x287c6d);
        const coins: [number, number, number][] = [
          [0.483, 1.31, 0.27],
          [0.127, 0.396, 0.545],
          [-0.491, 0.369, 0.489],
          [-0.549, 0.891, -0.416],
          [0.584, 0.909, -0.349],
          [-0.462, 0.25, -0.332],
          [-0.485, 0.754, -0.438],
        ];
        return {
          scene,
          duration,
          framing: (a) => [
            3.48 + 0.43 * gate(a, 0, 0.16, 1.3, 2.4),
            0.897 + 0.041 * gate(a, 0, 0.2, 1.77, 2.54),
          ],
          dispose() {
            target.dispose();
            inside.dispose();
            bubble.dispose();
          },
          draw(t, a) {
            const flaring = a > -0.25 && a < duration;
            lastDrawT = t;
            if (
              flaring ||
              flaring !== lastDrawFlaring ||
              Math.abs(t - lastRenderedT) >= (table ? 0.06 : 0.033)
            ) {
              innerDirty = true;
            }
            lastDrawFlaring = flaring;
            const b = Math.max(0, a);
            const quiet = 1 - smooth(1.5, duration, b);
            const wave = (t0: number, omega: number, damp: number) =>
              ring(b, t0, omega, damp) * quiet;
            // Poke, squash, and spring clear of the mat. The body lengthens in the
            // air and the landing pushes the next squash deeper.
            const hop = 0.2 * arc(a, beats.leap, beats.land);
            // Now and then a bubble lets go and the whole cube shivers.
            const shiver = ring(t % 9.1, 6.2, 11.5, 2.6);
            const squeeze =
              -0.337 * wave(0, 13.4, 2.37) -
              0.13 * wave(beats.land, 13.4, 3.1) +
              0.024 * Math.sin(t * 2.37) -
              0.045 * shiver;
            const sway =
              0.056 * Math.sin(t * 1.89) +
              0.362 * wave(0.093, 10.53, 1.92) +
              0.06 * ring(t % 9.1, 6.25, 9.4, 2.2);
            set(16, shift(0, hop, 0));
            const pulse = gate(a, 0.01, 0.19, 0.576, 1.84);
            uniforms.squeeze.value = squeeze;
            uniforms.sway.value = sway;
            uniforms.tm.value = t;
            uniforms.pulse.value = pulse;
            const wobble = wave(0.174, 11.62, 1.87);
            set(
              1,
              shift(
                -0.285 + 0.035 * wobble + 0.036 * Math.sin(t),
                1.003 +
                  0.04 * Math.sin(1.67 * t) -
                  0.12 * wobble +
                  0.44 * squeeze +
                  1.04 * Math.min(0, squeeze),
                0.122 + 0.049 * Math.sin(t * 0.88),
              )
                .multiply(
                  rot(Y, 0.642 + 0.218 * Math.sin(0.953 * t) + 0.353 * wobble),
                )
                .multiply(rot(X, 0.11 * Math.sin(0.93 * t) - 0.24 * wobble))
                .multiply(rot(Z, 0.239 + 0.395 * wobble)),
            );
            set(
              2,
              shift(
                0.351 - 0.041 * wobble,
                0.429 + 0.032 * Math.sin(t * 1.34) + 0.075 * wave(0.173, 12, 2),
                -0.113,
              )
                .multiply(rot(Y, 0.16 - 0.28 * Math.sin(t * 0.722)))
                .multiply(rot(Z, -0.323 - 0.27 * wave(0.12, 9.51, 1.73)))
                .multiply(rot(X, 0.235 * wobble)),
            );
            coins.forEach(([x, y, z], i) => {
              const q = wave(0.067 + i * 0.031, 8.57 + i * 0.41, 1.44);
              set(
                i + 3,
                shift(
                  x + 0.065 * q + 0.027 * Math.cos(t * 1.62 + i),
                  y +
                    0.04 * Math.sin(t * 1.79 + 3 * i) +
                    0.211 * q +
                    0.34 * y * squeeze +
                    (i === 0 ? 0.993 * Math.min(0, squeeze) : 0),
                  z + 0.03 * Math.cos(t + i),
                )
                  .multiply(
                    rot(Y, 0.74 + 0.63 * Math.sin(0.84 * t + i) + 0.72 * q),
                  )
                  .multiply(rot(X, 0.55 * Math.sin(t + i) + 1.07 * q))
                  .multiply(rot(Z, 0.25 * i + 0.3 * t)),
              );
            });
            for (let i = 10; i < 16; i++)
              set(
                i,
                shift(
                  0.04 * Math.sin(t * 1.5 + i) + 0.23 * sway,
                  0.886 + 0.072 * Math.sin(t * 1.6 + i) + 0.14 * wobble,
                  0,
                ).scale(V(1, 1 + 0.84 * squeeze, 1)),
              );
            const wide = 1.57 - squeeze - 0.9 * hop;
            contact(0, 0, wide, wide, 0.98 - 2.2 * hop);
            light(0, 0, wide + 0.37, wide + 0.37, 0.14 + 0.14 * pulse);
          },
        };
      },
    };
  },
});
