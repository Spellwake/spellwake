import * as THREE from "three";
import { wearShader, type WearSurface } from "spellwake-renderer-benchmark/wear-effects";
import type { PremiumSleeveSlug } from "./cosmetic-sleeve-3d";

export const sleeveAssetBase =
  (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ?? "/";

const finishes: Partial<Record<PremiumSleeveSlug, number>> = {
  emerald_dual_matte: 1,
  prismatic_holo: 3,
  gilded_foil_obsidian: 4,
};

/** The packed map stores press depth, metal coverage and grain in linear RGB. */
export function specialtyFinish(slug?: PremiumSleeveSlug) {
  if (!slug) return null;
  const mode = finishes[slug];
  if (mode === undefined) return null;
  if (slug === "gilded_foil_obsidian") {
    const path = `${sleeveAssetBase}materials/sleeves/prints/${slug}`;
    return { mode, ink: path + "-ink.webp", relief: path + "-relief.webp", flat: path + "-ink.webp" };
  }
  const path = `${sleeveAssetBase}cosmetics/sleeves/${slug}`;
  return { mode, ink: path + ".svg", relief: path + ".png", flat: path + ".webp" };
}

// The light is fixed in camera space. A stationary foil always reflects the same glints.
const lamp = new THREE.Vector3(-0.105, 0.21, 0.98).normalize();
const shaderV = `
varying vec2 st;
varying vec3 eye,nrm,ax,ay;
void main(){
 st=uv;
 vec4 mvPos=vec4(position,1.);
 vec3 locN=normal;
 vec3 locAx=vec3(1.,0.,0.);
 vec3 locAy=vec3(0.,1.,0.);
 #ifdef USE_INSTANCING
  mvPos=instanceMatrix*mvPos;
  mat3 instM=mat3(instanceMatrix);
  locN=instM*locN;
  locAx=instM*locAx;
  locAy=instM*locAy;
 #endif
 vec4 p=modelViewMatrix*mvPos;
 eye=-p.xyz;nrm=normalize(normalMatrix*locN);
 ax=normalMatrix*locAx;ay=normalMatrix*locAy;
 gl_Position=projectionMatrix*p;
}`;
const shaderF = `
varying vec2 st;
varying vec3 eye,nrm,ax,ay;
uniform vec3 lamp;
uniform sampler2D relief,lines;
uniform float mode;
float sq(float x){return x*x;}
float bell(float x,float w){return exp(-sq(x/w));}
float power(float x,float p){return pow(clamp(x,0.,1.),p);}
// Fixed islands of leaf. Only their brightness changes, even during a drag.
vec3 fleckSeed(vec2 cell){
 vec3 v=fract(cell.xyx*vec3(.1031,.1030,.0973));
 v+=dot(v,v.yxz+33.33);
 return fract((v.xxy+v.yzz)*v.zyx);
}
// A flake has a fixed local normal and a tiny footprint in the stamped metal.
// The signed distance to a reflected strip determines whether it can catch light.
float glints(vec2 uv,vec2 strips,float spread){
 vec3 seed=fleckSeed(floor(uv));
 vec2 f=fract(uv)-.5-(seed.xy-.5)*.33;
 vec2 miss=strips+spread*(seed.xy-.5);
 float footprint=length(fwidth(uv));
 float w=.038+min(.11,.07*sq(footprint));
 float spot=exp(-dot(f,f)/w)*.038/w;
 float acceptance=.047+.018*min(1.,footprint);
 float light=bell(miss.x,acceptance)+.76*bell(miss.y,acceptance);
 return spot*light*smoothstep(.34,.83,seed.z)*(1.-smoothstep(.68,1.45,footprint));
}
vec3 stamp(vec2 p,vec2 slope,float grain,float polish,float bright){
 // Two stationary strips reflected across the die. The half-vector is in sleeve space.
 vec2 r=p-vec2(3.85,3.26)*slope;
 vec2 strip=vec2(dot(r,vec2(.91,.426))+.42,dot(r,vec2(-.67,.74))+.96);
 float key=bell(strip.x,.43);
 float fill=bell(strip.y,.26);
 float width=.022+.39*fwidth(strip.x);
 float lip=bell(strip.x-.151+.027*grain,width)+.77*bell(strip.y+.093,width);
 float broad=bell(strip.x+.06,.135)+.64*bell(strip.y-.09,.098);
 vec2 reflected=strip-vec2(.14,-.09);
 float pin=glints(p*43.,reflected,.52);
 float fine=glints(p*85.,reflected,.73);
 float satin=.5+.5*cos(dot(r,vec2(3.6,-2.3)));
 vec3 amber=vec3(.54,.22,.038),gold=vec3(1.,.62,.13);
 vec3 champagne=vec3(1.,.84,.43),white=vec3(1.,.962,.83);
 vec3 leaf=amber*(.53+.19*polish)+gold*(.17+.31*satin+.24*bright);
 leaf+=gold*(.69*key+.46*fill)+champagne*(.91*broad+.95*lip);
 // Foil laid on the bevel catches more of the strip than broad flat faces.
 float ridge=1.-smoothstep(.48,.99,textureLod(relief,st,3.35).g);
 float flecks=(pin*9.+fine*6.)*(.16+1.38*ridge);
 leaf+=champagne*1.28*lip*ridge;
 return leaf*(.21+.94*polish)*clamp(1.+grain*.74,.54,1.45)+white*flecks;
}
void main(){
 vec3 v=normalize(eye),h=normalize(lamp+v);
 vec3 tx=normalize(ax),ty=normalize(ay);
 vec2 halfDir=vec2(dot(h,tx),dot(h,ty));
 vec2 q=(st-.5)*vec2(2.,2.8);
 float a=atan(q.y,q.x+.000001);
 float rad=length(q);
 vec3 ink=texture2D(lines,st).rgb;
 vec3 die=texture2D(relief,st).rgb;
 float wire=die.g,d=die.b-.5;
 vec2 px=vec2(1./1000.,1./1400.);
 vec2 du=vec2(px.x,0.),dv=vec2(0.,px.y);
 vec2 norm=vec2(texture2D(relief,st-du).r-texture2D(relief,st+du).r,texture2D(relief,st-dv).r-texture2D(relief,st+dv).r);
 vec3 normal=normalize(nrm+tx*norm.x*1.7+ty*norm.y*1.7);
 float spark=power(dot(h,normal),68.);
 float dir=halfDir.x*3.85+.78*halfDir.y;
 float lane=q.x+.34*q.y+dir;
 float fall=bell(lane,.54);
 float band=bell(lane-.12,.092);
 float edge=bell(lane+.45,.038);
 float az=.5+.5*cos(2.*a-6.*dir+.17*d);
 float rim=bell(min(1.-abs(q.x),1.396-abs(q.y))-.013,.004);

 vec3 base=pow(ink,vec3(2.2));
 vec3 col;
 // The light travels continuously in card coordinates. Mipmapped metal coverage controls the response of thin lines.
 float light=bell(lane-.04+.032*d,.215);
 float taper=smoothstep(.028,.27,rad);
 float glimmer=mix(.46,az,taper);
 float foil=.28+.66*glimmer+.36*fall+.91*light+1.41*band+.64*spark+.72*edge;

 float nl=max(0.,dot(normal,lamp));
 float line=smoothstep(.11,.91,wire);
 if(mode<.5){
  // The interior facets and the top gloss move at different rates.
  float pavilion=abs(q.x)/.438+abs(q.y)/.70;
  float core=1.-smoothstep(.91,1.01,pavilion);
  float cut=pow(.5+.5*cos(a*4.-dir*3.2),3.);
  float wet=bell(q.x+.39*q.y+dir*1.23,.086);
  float slit=bell(q.x+.39*q.y+dir*1.23+.126,.019);
  float mirror=bell(q.x-.50*q.y-dir*.68,.138);
  float fire=bell(pavilion-.7-.21*sin(dir*2.),.11);
  col=base*vec3(1.,.65,.74)*(.59+.53*glimmer+.48*core+.61*cut+.12*nl);
  col+=ink.r*ink.r*vec3(.73,.018,.032)*(.5*cut+.74*fire+.54*mirror+.65*core*fall);
  col+=vec3(1.,.34,.4)*(.116*wet+.054*slit+.017*mirror+.003*spark);
  col+=vec3(1.,.69,.56)*wire*(.49*foil+.36*core);
 }else if(mode<1.5){
  // Diffuse, compressed botanical relief with a soft grazing sheen.
  float sideLight=dot(norm,(halfDir+vec2(.12,.35))/max(.16,length(halfDir+vec2(.12,.35))));
  float velvet=pow(max(0.,1.-clamp(dot(normal,v),0.,1.)),1.6);
  col=base*(.81+.27*nl+.14*fall+.50*d);
  col+=vec3(.19,.63,.38)*(.023*velvet+.008*fall+.004);
  float imprint=1.-smoothstep(.36,.375,rad);
  col*=1.+(.32-.42*imprint)*line+.16*d;
  col+=vec3(.18,.52,.27)*max(sideLight,0.)*.55;
  col*=clamp(1.+sideLight*4.,.45,1.6);
  col+=vec3(.05,.17,.11)*line*(.037+.023*glimmer);
 }else if(mode<2.5){
  // Two elongated panels reflected in horizontally drawn anodized steel.
  float longBeam=bell(q.y+.09*q.x+halfDir.y*4.4+halfDir.x*.8,.28);
  float narrow=bell(q.y+.09*q.x+halfDir.y*4.4+halfDir.x*.8-.43,.075);
  float anisotropy=.16+.37*longBeam+.25*fall+.16*narrow+.23*spark;
  col=base*(.72+.30*nl+.59*d);
  col+=vec3(.54,.72,1.)*(1.-wire)*anisotropy*(.096+.16*d);
  // Keep the blue steel separate from its brass fillets and screws.
  vec3 brass=stamp(q,halfDir,d,.52+.41*ink.r,.27*glimmer+.31*nl);
  col=mix(col,brass,wire);
 }else if(mode<3.5){
  // Radial diffraction across obsidian film with a much brighter, etched silver net.
  float sweep=dir*2.75+q.x*2.67+q.y*.83;
  float field=rad*6.7+dot(q,vec2(cos(sweep),sin(sweep)))*1.35;
  vec3 order=.5+.5*cos(vec3(.0,2.09,4.18)+field+sweep);
  float glancing=bell(q.x+.34*q.y+dir*.76+.17*sin(q.y*3.1)-.22,.205);
  float boundary=smoothstep(0.,.36,min(1.-abs(q.x),1.4-abs(q.y)));
  float sheen=(.049+.041*glimmer+.47*glancing+.094*fall)*(.25+.75*boundary);
  float ridge=cos(rad*334.)*taper*(1.-smoothstep(.004,.014,fwidth(rad)));
  col=base*(.45+.22*glimmer);
  col+=order*order*vec3(.102,.153,.216)*sheen*(.89+.11*ridge);
  col+=wire*(order*(.26+1.87*glancing+1.19*band)+vec3(.18,.24,.35)*foil);
  col+=vec3(.4,.82,1.)*(.08*band+.044*edge)*sheen;
 }else{
  // Hot-stamped foil. Keep the velvet dark, with foil glints confined to the stamping.
  float compass=pow(.5+.5*cos(4.*a+dir*4.),3.)*taper;
  float chisel=clamp(dot(ink,vec3(.7,.3,0.)),0.,1.);
  vec3 leaf=stamp(q,halfDir,d,pow(chisel,1.6),compass+.26*spark);
  vec3 velvet=base*(.62+.17*fall+.38*d)+vec3(.002)*fall;
  col=mix(velvet,leaf,wire);
 }
 col+=rim*vec3(.21,.22,.23)*(.13+.73*fall);
 col=max(vec3(0.),col);
 col=col*(1.+col*.19)/(1.+col*.88);
 gl_FragColor=vec4(col,1.);
 #include <colorspace_fragment>
}`;

/** Use the existing studio texture manager and geometry for the specialty panel. */
export function specialtyMaterial(
  mode: number,
  lines: THREE.Texture,
  relief: THREE.Texture,
  wear?: WearSurface | null,
) {
  return new THREE.ShaderMaterial({
    uniforms: {
      lamp: { value: lamp },
      mode: { value: mode },
      lines: { value: lines },
      relief: { value: relief },
      ...wear?.uniforms,
    },
    vertexShader: shaderV,
    fragmentShader: wear
      ? wearShader("film", true) +
        shaderF.replace("gl_FragColor=vec4(col,1.);", `
          vec4 diffuseColor = vec4(col,1.);
          float depthWear, matteWear;
          swWear(st, diffuseColor, depthWear, matteWear);
          gl_FragColor = diffuseColor;
        `)
      : shaderF,
  });
}

/** Radiused, open-topped clear holder. The actual card stays visible through the film. */
export function holderMaterial(rim: boolean) {
  return new THREE.ShaderMaterial({
    uniforms: { lamp: { value: lamp }, kind: { value: rim ? 1 : 0 } },
    transparent: true,
    depthWrite: false,
    side: rim ? THREE.DoubleSide : THREE.FrontSide,
    vertexShader: `varying vec3 p,n,angleX,angleY,toEye;
 void main(){
 p=position;
 n=normalize(normalMatrix*normal);
 angleX=normalize(normalMatrix*vec3(1.,0.,0.));
 angleY=normalize(normalMatrix*vec3(0.,1.,0.));
 vec4 view=modelViewMatrix*vec4(p,1.);
 toEye=-view.xyz;
 gl_Position=projectionMatrix*view;
 }`,
    fragmentShader: `varying vec3 p,n,angleX,angleY,toEye;
 uniform vec3 lamp;
 uniform float kind;
 float stripe(float v,float w){float z=v/w;return exp(-z*z);}
 void main(){
 vec3 eye=normalize(toEye);
 vec3 N=normalize(n);vec3 halfV=normalize(eye+lamp);
 float F=1.-abs(dot(N,eye));
 float tilt=dot(halfV,angleX)*4.3+dot(halfV,angleY)*1.1;
 float cloud=p.x+.42*p.y+tilt;
 float ref=stripe(cloud,.22)+.56*stripe(cloud-.34,.082)+.43*stripe(cloud+.86,.043);
 float sharp=pow(max(0.,dot(N,halfV)),100.);
 float bright=.5+.5*sin(2.3*p.y+p.x*1.66-tilt*2.8);
 float opacity=.024+.094*ref+.047*sharp+.09*F;
 vec3 tint=vec3(.58,.78,.98);
 if(kind>.5){
   vec2 outside=vec2(abs(p.x)-1.28,-p.y-1.79);
   float along=.13-length(max(outside,0.))-min(0.,max(outside.x,outside.y));
   float edge=stripe(along-.012,.009)+stripe(along-.113,.008);
   float rib=stripe(along-.088,.018);
   float caustic=stripe(along-.03-.013*bright,.008);
   tint=mix(vec3(.062,.144,.24),vec3(.68,.86,1.),clamp(.16+.42*ref+.32*bright+.46*edge+.22*F+.21*caustic-.19*rib,0.,1.));
   opacity=.21+.18*bright+.33*edge+.19*caustic+.18*ref+.12*sharp+.5*F;
 }else{
   float mouth=stripe(p.y-1.911,.006)+.7*stripe(p.y-1.886,.004);
   opacity+=mouth*(.46+.3*bright);
   tint+=vec3(.37)*ref;
 }
 gl_FragColor=vec4(tint,min(.94,opacity));
 #include <colorspace_fragment>
 }`,
  });
}
