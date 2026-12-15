import { flow } from "./threads";
import { labelCount } from "./fields";
import { burnField, burningFilm } from "./burn";

// The film and particles read the same field, in screen coordinates.
const filmSpace = `
uniform sampler2D movie;
uniform vec2 extent;
${burnField}
float border(vec2 point){
 return aspect<=1.?1.:clamp(min((.5+point.y)/.12,(.5-point.y)/.11),0.,1.);
}
float resolveFilm(vec2 p){
 float delay=.38*length(p)+.068*sin(9.*p.x+5.*p.y)+.054*cos(13.*p.y-3.*p.x);
 return smoothstep(6.16+delay,7.62+delay,time);
}
`;

// A very fine, irregular reveal bridges the last gaps between the points.
// The same surface then presents the unmodified movie between burns.
export const surfaceFragment = `#version 300 es
precision highp float;
in vec2 uv;
uniform float time,clockTime,aspect,playback;
${filmSpace}
${burningFilm}
out vec4 pixel;
void main(){
 vec2 point=(uv-.5)*vec2(aspect,-1.);
 vec2 filmUV=.5+point/extent;
 if(filmUV.y>1. || (filmUV.y<0. && (burning<.5 || point.y<-.5*extent.y-.5*burnRadius)))discard;
 float mask=border(point);
 if(playback>.5){
   pixel=texture(movie,filmUV)*mask;
   return;
 }
 float grain=fract(52.982*fract(dot(floor(gl_FragCoord.xy*.56),vec2(.06711,.00584))));
 if(burning>.5){
   pixel=scorch(point,texture(movie,filmUV).rgb,grain)*mask;
   return;
 }
 vec2 samplePos=point/vec2(aspect,min(1.,extent.y));
 float progress=smoothstep(.68,1.,resolveFilm(samplePos));
 float alpha=smoothstep(.55*grain,.45+.55*grain,progress)*mask;
 if(alpha<=0.)discard;
 pixel=vec4(texture(movie,filmUV).rgb,1.)*alpha;
}
`;

export const particleVertex = `#version 300 es
precision highp float;
${flow}
${filmSpace}
layout(location=1) in vec4 samples;
layout(location=2) in vec2 label;
uniform float spacing,pixelScale;
out vec4 tint;
out float softness;
out vec2 streak;
void main(){
 streak=vec2(0.);
 bool right=gl_VertexID==1;
 float u=right?.75:.25;
 vec2 samplePos=right?samples.zw:samples.xy;
 vec2 home=samplePos*vec2(aspect,min(1.,extent.y));
 vec3 burn=vec3(0.);
 if(burning>.5){
   burn=burnAt(home);
   if(abs(burn.x)>.41 || burn.y<.001 || fract(31.7*seed.z+u*.43)>.088){
     gl_Position=vec4(2.,2.,0.,1.);
     gl_PointSize=1.;tint=vec4(0.);softness=1.;return;
   }
 }
 vec3 image=textureLod(movie,.5+home/extent,0.).rgb;
 float depth=fract(seed.y*7.1+u*.81);
 float noise=fract(seed.w*13.6+u*.953);
 float angle=tau*fract(seed.x*5.63+u*.71);
 vec3 gold=amber(.14+.83*noise);
 vec2 pos;
 float alpha;
 float size;
 float sparkle=pow(.5+.5*sin(clockTime*6.+angle*3.+depth*10.),9.);
 vec3 color;
 softness=1.;
 if(burning>.5){
   // A few cinders lift off the live edge and cool in the updraft.
   float distanceToEdge=burn.x+fibers(home/burnRadius);
   float fuel=1.-smoothstep(.025,.17,abs(distanceToEdge));
   float life=fract(clockTime*(.86+.68*depth)+seed.x*13.+u);
   float lift=life*(.42+.81*depth);
   float wind=.16*sin(4.*life+angle)+.09*cos(7.*life+angle*.7);
   pos=home+burnRadius*vec2((wind+.33*(noise-.5))*life,-lift);
   alpha=burn.y*fuel*smoothstep(.0,.09,life)*(1.-smoothstep(.43,1.,life))*border(home);
   color=mix(vec3(1.,.16,.012),vec3(1.,.81,.37),1.-life)*(.94+.68*sparkle);
   size=pixelScale*(1.34+2.05*noise+sparkle)*(1.-.32*life);
   softness=.64;
   streak=vec2(.33*sin(angle+life*3.),-.71)*depth;
   size*=1.+length(streak);
 }else{
   float v,lane;
   vec2 point=launch(ribbon(u,v,lane),u);
   float split=smoothstep(5.27,6.11,time);
   point+=polar(angle+split*.86)*split*(.01+.068*noise);
   float form=resolveFilm(samplePos);
   float travel=smoothstep(5.76+.35*seed.w,7.49+.33*noise+.17*seed.y,time);
   float lockIn=mix(travel,form,smoothstep(.47,.92,travel));
   pos=mix(point,home,lockIn);
   pos+=polar(angle+lockIn*1.29)*.123*sin(lockIn*3.14159);
   pos=avoid(pos,.14,.028*(1.-lockIn));
   pos/=1.-(depth-.55)*.38*split*(1.-lockIn);
   float printed=smoothstep(.25,.91,lockIn);
   float brightness=.78+.38*depth+.65*sparkle;
   color=mix(gold*brightness,image*(1.32-.32*form),printed);
   alpha=handoff()*(1.-smoothstep(.85,1.,form))*mix(1.,border(home),printed);
   softness=1.-.84*printed;
   size=mix(pixelScale*(1.13+2.54*depth+.7*sparkle),spacing*1.58,smoothstep(.46,.98,lockIn));
   // A small group writes the controls as the rest of the frame resolves.
   if(gl_InstanceID<${labelCount}){
     if(time<7.13){
       float stencil=smoothstep(5.40+.28*noise,6.34+.30*depth,time);
       pos=mix(point,label,stencil);
       size=mix(size,pixelScale*1.94,stencil);
       color=mix(gold,vec3(1.,.87,.57),stencil);
       alpha=handoff()*(1.-smoothstep(6.67,7.13,time));
     }else alpha*=smoothstep(7.13,7.46,time);
   }
 }
 gl_Position=projectPoint(pos);
 gl_PointSize=max(1.,size);
 tint=vec4(color,alpha);
}
`;

export const particleFragment = `#version 300 es
precision highp float;
in vec4 tint;
in float softness;
in vec2 streak;
out vec4 pixel;
void main(){
 vec2 q=gl_PointCoord*2.-1.;
 float stretch=length(streak);
 if(stretch>.01){
   vec2 dir=streak/stretch;
   q=vec2(dot(q,dir),dot(q,vec2(-dir.y,dir.x))*(1.+1.48*stretch));
 }
 float r=dot(q,q);
 if(r>1.)discard;
 float core=1.-smoothstep(.29,1.,r);
 float falloff=mix(core,exp(-3.9*r)*core,softness);
 vec3 light=tint.rgb*(1.+softness*.45*exp(-7.*r));
 pixel=vec4(light,1.)*(falloff*tint.a);
}
`;
