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
float arrival(vec2 point){
 vec2 p=point/vec2(aspect,min(1.,extent.y));
 return 6.46+.90*length(p)+.075*sin(9.*p.x+5.*p.y)+.054*cos(13.*p.y-3.*p.x);
}
`;

// Bring the full-resolution film up behind the arriving points on the same wave.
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
 if(burning>.5){
   float grain=fract(52.982*fract(dot(floor(gl_FragCoord.xy*.56),vec2(.06711,.00584))));
   pixel=scorch(point,texture(movie,filmUV).rgb,grain)*mask;
   return;
 }
 float age=time-arrival(point);
 if(age<-.12)discard;
 vec3 rgb=texture(movie,filmUV).rgb;
 // Ink the outlines first. Fill behind the tips with the continuous image.
 vec2 d=vec2(.0012,.0012*extent.x/extent.y);
 vec3 across=texture(movie,filmUV+vec2(d.x,0.)).rgb-texture(movie,filmUV-vec2(d.x,0.)).rgb;
 vec3 along=texture(movie,filmUV+vec2(0.,d.y)).rgb-texture(movie,filmUV-vec2(0.,d.y)).rgb;
 float edge=smoothstep(.07,.66,max(length(across),length(along)));
 float fill=smoothstep(.04,.72,age);
 float ink=edge*smoothstep(-.12,.14,age)*(1.-fill);
 pixel=vec4(rgb*fill+vec3(.82,.55,.28)*ink,fill+ink)*mask;
}
`;

export const particleVertex = `#version 300 es
precision highp float;
${flow}
${filmSpace}
layout(location=1) in vec4 samples;
layout(location=2) in vec4 firstTarget;
layout(location=3) in vec4 secondTarget;
uniform float pixelScale;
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
   vec4 target=right?secondTarget:firstTarget;
   bool control=gl_InstanceID<${labelCount};
   home=target.xy;
   float hit=control?6.32+.26*depth:arrival(home)+.29*(noise-.5);
   float travel=smoothstep(5.54+.32*seed.w,hit,time);
   // Keep the burst soft and round. Only turn into strokes at the contours.
   vec2 delta=home-point;
   vec2 bend=vec2(delta.y,-delta.x)*(.85*(seed.y-.5));
   pos=point+travel*(delta+bend*(1.-travel));
   pos=avoid(pos,.14,.028*(1.-travel));
   float settled=smoothstep(.84,1.,travel);
   float scale=min(1.,sqrt(min(1.,extent.y)));
   streak=target.zw*1.6*settled;
   size=pixelScale*(4.5+5.*depth+3.*sparkle)*(control?1.:mix(.72,1.,scale));
   size=mix(size,pixelScale*(control?2.85:7.8*scale),settled);
   color=mix(gold,vec3(1.,.81,.49),settled)*(.82+.5*sparkle);
   alpha=handoff()*(.023+.16*pow(depth,4.)+.13*sparkle)*(control?1.:scale);
   if(control){
     alpha=mix(alpha,.68,settled)*(1.-smoothstep(6.62,7.10,time));
   }else{
     alpha*=mix(1.,border(home)*scale,settled)*(1.-smoothstep(.02,.40,time-hit));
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
