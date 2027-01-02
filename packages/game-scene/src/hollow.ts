import * as T from "three";
import { companion, gate, shadow, smooth } from "./companion";
import { readPetPart } from "./pet-bakes";
import { bump, petActions } from "./pet-motion";
const { duration, beats } = petActions.hollow;
/** Lensed accretion disk using the Blackwell ray lookup and a seamless turbulence atlas. */
export const hollow = companion({
  name: "Hollow",
  azimuth: 0.2,
  elevation: 0.266,
  scale: 0.84,
  pick: [1.02, 1.27, 0.86, 0.76],
  async load(base) {
    const data = await readPetPart(base, "hollow", "flow", 29368320);
    function texture(
      src: Uint8Array,
      w: number,
      h: number,
      format: T.PixelFormat,
    ) {
      const map = new T.DataTexture(src, w, h, format);
      map.magFilter = map.minFilter = T.LinearFilter;
      map.wrapS = T.RepeatWrapping;
      map.needsUpdate = true;
      return map;
    }
    const offset = 4096 * 1537 * 2;
    const paths = texture(
      new Uint8Array(data, 0, offset),
      4096,
      1537,
      T.RGFormat,
    );
    paths.wrapS = T.ClampToEdgeWrapping;
    const flow = texture(
      new Uint8Array(data, offset),
      2048,
      2048,
      T.RGBAFormat,
    );
    flow.generateMipmaps = true;
    flow.minFilter = T.LinearMipmapLinearFilter;
    return {
      dispose() {
        paths.dispose();
        flow.dispose();
      },
      create() {
        const scene = new T.Group();
        const uniforms = {
          paths: { value: paths },
          flow: { value: flow },
          offset: { value: 0 },
          tm: { value: 0 },
          pull: { value: 0 },
          swirl: { value: 0 },
          flash: { value: 0 },
          size: { value: 1 },
          wave: { value: 0 },
        };
        const field = new T.Mesh(
          new T.PlaneGeometry(3.7, 3.7),
          new T.ShaderMaterial({
            uniforms,
            transparent: true,
            depthWrite: false,
            vertexShader: `
 varying vec2 screen;
 varying float yaw,el;
 void main(){
   vec3 eye=(inverse(modelViewMatrix)*vec4(0.,0.,0.,1.)).xyz;
   yaw=atan(eye.x,eye.z);
   el=clamp(asin(normalize(eye).y),-.96,1.19);
   screen=uv-.5;
   vec4 center=modelViewMatrix*vec4(0.,0.,0.,1.);
   center.xy+=position.xy*length(modelMatrix[0].xyz);
   gl_Position=projectionMatrix*center;
 }`,
            fragmentShader: `
 uniform sampler2D paths,flow;
 uniform float offset,tm,pull,swirl,flash,size,wave; varying float yaw,el; varying vec2 screen;
 const float pi=3.14159265;
 float peak(float t,float w){return exp(-t*t/(w*w));}
 float hash(vec3 p){p=fract(p*.1031);p+=dot(p,p.zyx+31.32);return fract((p.x+p.y)*p.z);}
 float dust(vec3 p,float density){
 vec3 i=floor(p);vec3 q=p-i-.5;
 float h=hash(i);
 vec3 j=vec3(hash(i+21.),hash(i+78.),hash(i+124.));
 q-=.6*(j-.5);
 return smoothstep(density,1.,h)*exp(-dot(q,q)*133.);
 }
 float u(float b,float row){return dot(texture2D(paths,vec2(b/13.,(row+.5)/1537.)).rg,vec2(.00389105,.99610895));}
 vec3 heat(float f){
 return f*vec3(1.24,.183,.035)+f*f*vec3(.247,.43,.069)+pow(f,3.2)*vec3(.19,.38,.34);
 }
 vec4 disk(vec3 hit,float b,float power,float clock,float order){
 float r=length(hit);
 float d=(r-2.97+.33*power)/(5.43-2.24*power);
 float a=atan(hit.z,hit.x)/(2.*pi);
 float swirl=clock*(.44/pow(max(.84,r/3.),1.5));
 float y=d+.023*sin(12.566*a+tm*.4)+.016*sin(a*31.416-tm*.39+2.*d);
 vec2 uv=vec2(a+swirl+.92*d,y);
 vec4 n=texture2D(flow,uv);
 vec4 n2=texture2D(flow,vec2(a+swirl*.71+1.4*d,d+.025*n.b));
 vec4 n3=texture2D(flow,vec2(a+swirl*.84+d*1.2,d*.8+.019*(n2.b-.5)));
 y=d+.063*(n.b-.5)+.038*(n2.b-.5)+.012*(n.g-.5);
 float gas=max(.01,.12+.84*n3.r+.72*n2.g+.55*n.g-.6);
 float rim=smoothstep(-.04,.083,y)*(1.-smoothstep(.41,1.035,y));
 float w=rim*(.85+.52*gas)*(1.59-1.18*y);
 float phase=y*151.+n2.b*2.4+n.r*1.3;
 float threads=.5+.5*sin(phase)*(1.-smoothstep(.35,2.88,fwidth(phase)));
 float braid=sin(phase*.445+17.*n3.r+5.*n2.b);
 float f=w*(.189+gas*.52+.82*pow(threads,5.)+.36*peak(braid,.32)*n.g);
 f+=.43*w*pow(n3.g,3.)*(1.-smoothstep(.15,.72,d));
 f+=.62*peak(y-.073,.047)+.54*peak(y-.037,.014);
 f+=.54*peak(y-.76,.011)*n3.b+.51*peak(y-.882,.008)*n.r;
 f*=.605+max(0.,power)*.49;
 vec3 emission=heat(f)*mix(vec3(1.),vec3(.36,.74,3.13),smoothstep(.38,.986,d));
 emission+=vec3(.124,.073,.51)*max(0.,w)*smoothstep(.46,.98,d);
 emission+=vec3(.5,.31,.16)*smoothstep(.77,1.,n3.a)*rim;
 return vec4(emission,clamp(rim*1.65,0.,1.));
 }
 void main(){
 vec2 p=screen*21.2;
 float frame=1.-smoothstep(9.,10.45,length(p));
 p/=size;
 float clock=tm*.153+offset+swirl;
 float spin=-.241+.052*sin(.53*tm)+.123*pull;
 p.y-=.3*sin(1.58*tm)-.3*pull;
 vec2 q=mat2(cos(spin),-sin(spin),sin(spin),cos(spin))*p;
 float b=length(q);
 float incl=max(.07,abs(el))+.037*sin(tm*.73)+.038*pull;
 float cy=cos(incl),sy=sin(incl);
 vec3 observer=vec3(0.,sy,cy);
 vec3 axis=vec3(q.x,q.y*cy,-q.y*sy)/max(.0001,b);
 float phi=atan(sy,-axis.y);
 float esc=mix(u(b,1536.)*10.,pi+2./max(1.,b)+2.95/(1.+b*b),smoothstep(5.,8.,b));
 vec3 ray=cos(esc)*observer+sin(esc)*axis;
 ray.xz=mat2(cos(yaw),sin(yaw),-sin(yaw),cos(yaw))*ray.xz;
 float fade=1.-smoothstep(7.4,12.8,b);
 vec3 color=vec3(.0022,.0042,.012)+vec3(.013,.004,.028)*fade;
 float mist=texture2D(flow,vec2(.54+.15*ray.x,.5+.21*ray.y)).b;
 color+=vec3(.043,.027,.118)*mist*mist*fade;
 float haze=texture2D(flow,vec2(.45+.24*ray.z,.5+.31*ray.y)).g;
 color+=vec3(.071,.126,.236)*pow(haze*mist,2.)*fade;
 color+=dust(ray*53.,.86)*vec3(.76,.9,1.24)+dust(ray*89.,.76)*vec3(.34,.28,.47);
 float loc=b-2.598;
 color*=smoothstep(-.05,.015,loc);
 float veil=1.;
 for(int k=2;k>=0;k--){
   float angle=phi+float(k)*pi;
   float inv=u(b,angle*512./pi);
   if(b<12.88&&inv>.095&&inv<.42){
     vec3 h=(cos(angle)*observer+sin(angle)*axis)/inv;
     float dop=1.-.434*h.x/length(h);
     h.xz=mat2(cos(yaw),sin(yaw),-sin(yaw),cos(yaw))*h.xz;
     vec4 disc=disk(h,b,pull,clock,float(k));
     if(k==0)veil=1.-disc.a;
     color=color*(1.-disc.a)+disc.rgb*dop*(1.-float(k)*.16);
   }
 }
 color+=veil*vec3(1.58,.94,.49)*(.24*peak(loc,.23)+2.7*peak(loc,.035)+.4*peak(loc-.088,.017))*(1.+pull);
 color+=vec3(.38,.116,.027)*peak(loc-.33,.87)*smoothstep(-.8,.5,loc);
 float ellipse=length(vec2(q.x,q.y/(.17+sy)));
 color+=vec3(.43,.095,.014)*peak(ellipse-4.12,2.73)*smoothstep(-.53,.37,loc);
 color+=vec3(.19,.082,.35)*peak(b-4.,2.91)*(.15+.55*pull)*smoothstep(-.34,.48,loc);
 color+=vec3(2.1,.91,.36)*flash*peak(q.y,.061)*exp(-abs(q.x)*.17)*(1.-smoothstep(5.3,9.2,abs(q.x)))*smoothstep(-.05,.1,loc);
 color+=vec3(1.1,.57,.16)*flash*peak(loc-.14,.47);
 // What fell in is answered by one ring of light, running out through the haze.
 float front=3.+7.2*wave;
 color+=vec3(.74,.5,1.5)*(peak(b-front,.19)+.3*peak(b-front+.5,.7))*smoothstep(0.,.07,wave)*pow(1.-wave,1.4)*smoothstep(-.05,.1,loc);
 gl_FragColor=vec4(color,frame*(1.-smoothstep(6.4,10.49,b)));
 #include <tonemapping_fragment>
 #include <colorspace_fragment>
 }`,
          }),
        );
        field.frustumCulled = false;
        field.position.y = 1.21;
        scene.add(field);
        // A violet pool on the mat ties the floating disk to the table.
        const pool = shadow(scene, 0x24103d);
        let first = true;
        return {
          scene,
          trigger() {
            if (!first) uniforms.offset.value += 1.08;
            first = false;
          },
          duration,
          framing: () => [3.7, 1.21],
          draw(time, age) {
            const u = Math.min(1, Math.max(0, (age - beats.fall) / (beats.gulp - beats.fall)));
            const swell = bump(age, 0, beats.swell, 0.62);
            // Billow out, fall faster and faster, swallow, then slowly breathe back.
            const pull = u ** 2.1 * (1 - smooth(1.5, beats.calm, age)) - 0.3 * swell;
            const gulp = gate(age, beats.gulp - 0.05, beats.gulp + 0.05, 1.4, 1.95);
            uniforms.tm.value = time;
            uniforms.pull.value = pull;
            uniforms.swirl.value = 1.08 * (0.6 * u ** 2.4 + 0.4 * smooth(beats.gulp - 0.2, 2.5, age));
            uniforms.flash.value = gate(age, 1.16, beats.gulp, beats.gulp, 1.62);
            uniforms.size.value = 1 + 0.05 * swell - 0.13 * Math.max(0, pull) + 0.19 * gulp;
            uniforms.wave.value = Math.min(1, Math.max(0, (age - beats.wave) / 0.78)) % 1;
            const spread = 1.5 + 0.22 * swell - 0.34 * Math.max(0, pull) + 0.2 * gulp;
            pool(0, 0.1, spread, spread * 0.8, 0.6 + 0.2 * Math.max(0, pull));
          },
        };
      },
    };
  },
});
