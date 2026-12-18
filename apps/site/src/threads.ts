import { markPulseCount } from "./trail";

export const MARK_RELEASE = 5.02;
const releaseSpread = 0.14;
const fadeDuration = 0.22;
export const STRANDS_END = MARK_RELEASE + releaseSpread + fadeDuration;

// Pointer input, strands and the particles they release use the same viewport units.
export function markLayout(aspect: number, chapter: number) {
  return chapter > 3
    ? { size: Math.min(0.315, aspect * 0.465), centerY: aspect <= 1 ? -0.22 : -0.23 }
    : { size: Math.min(0.61, aspect * 0.91), centerY: -0.008 };
}

// Both passes evaluate the same moving curve. A pair of particles takes off at
// one quarter and three quarters of each stroke as its ends fade.
export const flow = `
layout(location=0) in vec4 seed;
uniform float time,clockTime,aspect,chapter,finish;
uniform vec2 mark;
uniform vec3 pointer[6];
uniform sampler2D paths;
const float tau=6.2831853;
vec2 polar(float a){return vec2(cos(a),sin(a));}
mat2 spin(float a){return mat2(cos(a),sin(a),-sin(a),cos(a));}
float side(){return float(gl_InstanceID%2);}
vec2 center(){return vec2(0.,mark.y);}
float releaseAge(){return time-${MARK_RELEASE}-${releaseSpread}*seed.w;}
float handoff(){return smoothstep(0.,${fadeDuration},releaseAge());}
vec3 amber(float v){
 return mix(vec3(.77,.337,.095),vec3(1.,.825,.51),clamp(v,0.,1.));
}
vec2 avoid(vec2 pos,float radius,float reach){
 if(pointer[0].z+pointer[5].z<.001) return pos;
 vec2 offset=vec2(0.);
 float strength=0.;
 for(int i=0;i<6;i++){
   vec2 delta=pos-pointer[i].xy;
   float len=length(delta);
   float weight=(1.-smoothstep(0.,radius,len))*pointer[i].z;
   if(weight>strength){
     offset=delta/max(radius*.30,len);
     strength=weight;
   }
 }
 return pos+spin(.13+.74*(seed.z-.5))*offset*strength*reach*(.59+.71*seed.w);
}
vec2 ribbon(float u,out float v,out float width){
 float sideId=side();
 float size=mark.x;
 float seconds=chapter>3.?clockTime:min(time,5.46);
 // Keep running along each path. Ends taper separately instead of connecting
 // the two tips across the center when a filament wraps.
 float lengthOfStroke=.016+.082*seed.z*seed.z+(seed.z>.93?.225*seed.z:0.);
 float head=fract(seed.x+seconds*(.105+.32*seed.y));
 float phase=clamp(head*(1.+lengthOfStroke)-lengthOfStroke*(1.-u),0.,1.);
 v=mix(1.-phase,phase,sideId);
 float row=v*float(textureSize(paths,0).x-1);
 ivec2 cell=ivec2(int(row),int(sideId));
 vec3 band=mix(texelFetch(paths,cell,0).xyz,texelFetch(paths,ivec2(min(cell.x+1,textureSize(paths,0).x-1),cell.y),0).xyz,fract(row));
 width=seed.w+.018*sin(v*16.+seconds*3.+seed.x*tau);
 float edge=step(.945,seed.y);
 width=mix(width,seed.w<.5?.012:.988,edge);
 vec2 home=vec2(mix(band.x,band.y,clamp(width,0.,1.)),band.z)*size;
 float phaseAngle=tau*seed.w+seconds*1.76+v*5.;
 float flight=chapter>3.?1.-finish:1.-smoothstep(.6,2.61+seed.x*.53,time-.44*seed.y-.16*u);
 float toss=chapter>3.?0.:smoothstep(1.83,2.54,time-.24*u)*(1.-smoothstep(2.53,3.48,time-.23*seed.y-.20*u))*smoothstep(.45,.95,seed.x);
 float loose=flight+toss*.72;
 float breath=sin(seconds*2.7+v*8.+sideId*3.);
 float squeeze=chapter>3.?0.:smoothstep(4.55,4.99,time);
 home*=1.+.008*breath-.13*squeeze;
 // Narrow bundles arrive from the lower edges and curl around each other.
 float family=floor(seed.w*11.)/11.;
 float arc=tau*family+2.6*loose+u*.25*loose+sin(phaseAngle)*.28;
 vec2 drift=polar(arc)*(.14+.93*seed.z)*loose;
 drift.x*=min(1.65,aspect+.51);
 drift.y+=.38*flight*flight;
 home=spin((1.-2.*sideId)*loose*1.2)*home+drift;
 float freeEnd=smoothstep(.94,1.,seed.x)*(.5+.5*sin(seconds*2.5+v*5.+seed.z*12.));
 home+=polar(phaseAngle)*size*(.0017+.080*freeEnd);
 return home+center();
}
vec2 launch(vec2 start,float u){
 // Each spark leaves its own point on the mark. Uniform angles and a
 // spread of speeds keep the center populated as the faster sparks escape.
 float age=clamp(releaseAge(),0.,1.);
 float power=1.-pow(1.-age,2.6);
 float a=tau*(seed.x+4.*u*seed.y);
 float speed=sqrt(-log(max(.002,1.-fract(seed.z+4.*u*seed.w))));
 vec2 velocity=polar(a)*speed*vec2(max(.34,.39*aspect),.46);
 return start*(1.-.7*power)+velocity*power;
}
vec4 projectPoint(vec2 p){return vec4(p*vec2(2./aspect,-2.),0.,1.);}
`;

export const strandVertex = `#version 300 es
precision highp float;
${flow}
uniform vec4 bursts[${markPulseCount}];
out vec4 color;
// Work in logo heights so the force has the same reach on a phone and a desktop.
vec2 hoverPush(vec2 delta){
 float r2=dot(delta,delta);
 // A gentle push on the outer strands, with a steeper gradient near the pointer.
 float push=.046*exp2(-5.5*r2)+.068*exp2(-34.*r2);
 return delta*inversesqrt(r2+.00065)*push;
}
vec2 interactiveMark(vec2 pos,float u,float response,out float flash){
 float size=mark.x;
 flash=0.;
 if(response<=0.||(pointer[0].z<.001&&clockTime-bursts[0].z>=.54))return pos;
 // Blend a little of the trailing field into the live point. Vary the bend
 // by strand so the fibers keep their texture as they part.
 vec2 offset=vec2(0.);
 if(pointer[0].z>.001){
   vec2 live=hoverPush((pos-pointer[0].xy)/size);
   vec2 tail=hoverPush((pos-pointer[2].xy)/size);
   offset=mix(live,tail,.22)*pointer[0].z*(.68+.64*seed.z);
 }
 // Newer pulses take over nearby strands as they rise, leaving the earlier
 // motion to settle behind a drag. A hold always uses single-click strength.
 vec2 scatter=vec2(0.);
 for(int i=${markPulseCount - 1};i>=0;i--){
   vec4 burst=bursts[i];
   float age=clockTime-burst.z;
   if(age>=.54)continue;
   float growth=burst.w;
   vec2 delta=(pos-burst.xy)/size;
   float r2=dot(delta,delta);
   float jitter=fract(seed.x*37.+seed.z*19.+burst.z*1.71);
   float t=age-.034*jitter;
   float kick=smoothstep(0.,.035+.04*seed.w,t)*(1.-smoothstep(.075,.28+.22*seed.y,t));
   float proximity=1.-smoothstep(.46,.72,length(burst.xy-center())/size);
   float weight=proximity*kick*exp2(-24.*r2/(1.+3.2*growth));
   float force=.65+2.85*growth;
   vec2 outward=delta*inversesqrt(r2+.001);
   float angle=tau*jitter+t*(seed.w-.5)*34.+.5*u*sin(32.*t+tau*seed.z);
   float loose=smoothstep(.82,1.,seed.y);
   vec2 motion=outward*(.044+.065*seed.z+.055*growth)+polar(angle)*(.055+.12*loose+.045*u);
   scatter=mix(scatter,force*motion,weight);
   flash=mix(flash,force*(.72+3.*loose),weight);
 }
 mat2 bend=spin(.1+.58*(seed.w-.5))*size*response;
 vec2 base=pos+bend*offset;
 if(flash<=0.)return base;
 vec2 shift=bend*scatter;
 // In the opening, let strands fly past the viewport without bunching
 // against its edges. Only the closing mark has a wordmark to clear.
 if(chapter<=3.)return base+shift;
 vec2 edge=mix(vec2(-.48*aspect,-.48),vec2(.48*aspect,-.058),step(vec2(0.),shift));
 float sideReach=min(1.,abs(base.x+shift.x)/min(.44*aspect,.39));
 edge.y-=sign(shift.y)*(.075*sideReach*sideReach+.032*seed.x);
 vec2 room=max(vec2(.005),(edge-base)*sign(shift));
 return base+room*tanh(shift/room);
}
void main(){
 float u=float(gl_VertexID)/8.;
 float angle=seed.x*tau;
 float taper=.23+.77*sin(u*3.14159);
 float spark=pow(.5+.5*sin(seed.w*49.+clockTime*4.+u*2.),5.);
 if(chapter>2.12&&chapter<2.88){
   float v=smoothstep(2.12,2.88,chapter);
   float travel=smoothstep(0.,1.,v+(seed.x-.5)*.15);
   float radius=aspect<=1.?min(.58*aspect,.35)*.39:min(.30*aspect,.50)*.39;
   vec2 start=aspect<=1.?vec2(0.,-.154):vec2(-.21*aspect,0.);
   vec2 end=aspect<=1.?vec2(0.,-.169):vec2(.218*aspect,0.);
   vec2 pos=mix(start,end,travel)+polar(angle+(u-.5)*.4+travel*3.3)*(radius+(seed.y-.5)*.048);
   pos+=vec2((seed.z-.5)*.28,-.3*sin(seed.y*5.+u*.8))*sin(travel*3.14159);
   float a=step(.91,seed.w)*sin(v*3.14159)*(.064+.16*spark)*taper;
   gl_Position=projectPoint(pos);
   color=vec4(amber(seed.y)*a,a);
   return;
 }
 float v,lane;
 vec2 p=ribbon(u,v,lane);
 bool endMode=chapter>3.;
 // Fade ribbons in place. Only detached sparks fly out.
 float response=endMode?finish:1.-smoothstep(4.86,${MARK_RELEASE},time);
 float flash;
 p=interactiveMark(p,u,response,flash);
 if(!endMode&&response<1.)p=avoid(p,.14,.028*(1.-response));
 float lit=.5+.5*sin(19.*mix(1.-v,v,side())-clockTime*5.8+lane*5.);
 float ripple=.5+.5*cos(114.*lane+.65*sin(v*13.+clockTime*2.)+.4*clockTime);
 float glint=(.12+.88*pow(lit,5.))*(.24+.76*ripple);
 vec3 hue=amber(.74-.67*v+seed.x*.16+.31*spark);
 float early=1.-smoothstep(1.45,3.54,time);
 float alpha=(.013+.058*glint+.035*spark)*(.34+.66*seed.w);
 alpha+=.052*step(.945,seed.y);
 alpha*=taper*(.68+.75*min(1.,aspect));
 alpha*=1.+.64*smoothstep(2.54,3.91,time);
 if(endMode){
   alpha*=finish*.44*(1.+flash);
 }else{
   float reveal=smoothstep(.42,1.42,time-seed.y*.60-.17*u);
   alpha*=reveal*(1.-handoff())*(1.+.88*early)*(1.+flash*response);
   alpha*=1.+smoothstep(4.84,5.4,time)*1.2;
 }
 color=vec4(hue*alpha,alpha);
 gl_Position=projectPoint(p);
}
`;

export const colorFragment = `#version 300 es
precision highp float;
in vec4 color;
out vec4 pixel;
void main(){pixel=color;}
`;

export const fullVertex = `#version 300 es
out vec2 uv;
void main(){
 uv=vec2((gl_VertexID<<1)&2,gl_VertexID&2);
 gl_Position=vec4(uv*2.-1.,0.,1.);
}
`;

export const glowFragment = `#version 300 es
precision highp float;
in vec2 uv;
uniform vec2 direction;
uniform sampler2D image;
out vec4 pixel;
void main(){
 vec4 a=texture(image,uv)*.227;
 a+=.316*(texture(image,uv+direction*1.385)+texture(image,uv-direction*1.385));
 a+=.0705*(texture(image,uv+direction*3.23)+texture(image,uv-direction*3.23));
 pixel=a;
}
`;

export const atmosphereFragment = `#version 300 es
precision highp float;
in vec2 uv;
uniform float time,aspect,chapter,finish;
uniform sampler2D lines,glow;
out vec4 pixel;
void main(){
 vec2 pos=(uv-.5)*vec2(aspect,1.)-vec2(0.,chapter>3.?.23:0.);
 vec3 line=texture(lines,uv).rgb;
 vec3 bloom=texture(glow,uv).rgb;
 float flare=smoothstep(4.70,5.24,time)*(1.-smoothstep(5.24,6.22,time));
 float field=chapter>3.?finish:(1.-smoothstep(5.5,6.23,time))*smoothstep(.54,2.7,time);
 vec3 air=vec3(1.,.58,.27)*exp(-dot(pos,pos)*10.)*(.055+.31*flare)*field;
 // Diffuse the flash, then bring the detail back as sparks find the cards.
 float burst=smoothstep(${MARK_RELEASE},5.37,time)*(1.-smoothstep(5.90,6.57,time));
 vec3 rgb=line*(1.04-.54*burst)+bloom*(.62+.54*burst)+air;
 // Soft roll-off keeps overlapping fibers warm.
 vec3 knee=vec3(.67,.54,.34),span=vec3(.34,.38,.33);
 rgb=min(knee,rgb)+span*(1.-exp(-max(rgb-knee,0.)/span));
 pixel=vec4(rgb,min(1.,max(max(rgb.r,rgb.g),rgb.b)));
}
`;
