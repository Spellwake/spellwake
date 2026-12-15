import { flow } from "./threads";
import { labelCount } from "./fields";

export const glassVertex = `#version 300 es
precision highp float;
${flow}
layout(location=1) in vec4 top;
layout(location=2) in vec4 bottom;
layout(location=3) in vec2 label;
uniform vec2 extent;
out vec2 uv;
out float screenY;
flat out vec3 pigment;
flat out float fade,printed;
void main(){
 // Two triangles per cell, with exactly shared corners at rest.
 bool second=gl_VertexID>=3;
 vec2 a=top.xy, b=second?bottom.xy:top.zw, c=second?bottom.zw:bottom.xy;
 vec2 vertex=gl_VertexID%3==0?a:(gl_VertexID%3==1?b:c);
 vec2 viewport=vec2(aspect,min(1.,extent.y));
 vec2 centerUV=(a+b+c)/3.;
 vec2 destination=centerUV*viewport;
 uv=.5+vertex*viewport/extent;
 screenY=vertex.y+.5;
 float u=second?.75:.25;
 float noise=fract(seed.w*13.6+u*.953);
 float turn=fract(seed.x*5.63+u*.71);
 float depth=fract(seed.y*7.1+u*.81);
 float spinAmount=0.,scale=1.,z=0.;
 vec2 tileSize=viewport;
 vec2 pos;
 pigment=amber(.23+.7*noise);
 if(chapter>0.){
   // A shallow radial ripple passes through the film, without an updraft.
   float delay=length(centerUV)*.29+.118*noise;
   float t=smoothstep(.006+delay,.595+delay,chapter);
   float lift=sin(t*1.5708);
   vec2 radial=destination/max(.006,length(destination));
   vec2 drift=polar(tau*turn)*vec2(.24,.154);
   pos=destination+(radial*(.08+.24*depth)+drift)*lift;
   pos+=polar(tau*seed.z+lift*2.)*sin(t*3.14159)*.05;
   z=(depth-.41)*lift*.32;
   spinAmount=lift*(3.+turn*4.);
   scale=1.-.82*smoothstep(0.,.95,t);
   fade=1.-smoothstep(.13,.97,t);
   tileSize=mix(viewport,max(viewport,vec2(.80,.6)),smoothstep(.01,.52,t));
   printed=1.-.92*smoothstep(.0,.70,t);
   pigment*=.32+.72*pow(noise,4.)+.53*pow(abs(cos(t*17.+seed.z*5.)),14.);
 }else{
   float take=handoff();
   float start=5.68+.42*seed.w+.20*noise;
   float form=smoothstep(start,7.37+.48*noise+.18*seed.y,time);
   float v,lane;
   vec2 point=launch(ribbon(u,v,lane),u);
   float split=smoothstep(5.27,6.11,time);
   point+=polar(tau*turn+split*.86)*split*(.01+.078*noise);
   // The path bends in depth, then straightens as its texture locks in.
   pos=mix(point,destination,form);
   pos+=polar(turn*tau+form*.95)*.123*sin(form*3.14159);
   pos=avoid(pos,.18,.105*(1.-form));
   z=(depth-.55)*.38*split*(1.-form);
   tileSize=mix(max(viewport,vec2(1.06,.90)),viewport,smoothstep(.42,1.,form));
   scale=mix(.21+.33*noise,1.,smoothstep(.53,1.,form));
   fade=take;
   printed=smoothstep(.22,.95,form);
   spinAmount=(1.-form)*(3.1+turn*4.2);
   pigment*=.62+.45*pow(noise,4.)+.43*pow(abs(cos(time*6.+turn*18.)),12.);
   // Some of the pairs briefly trace the real header and footer. Re-seed
   // their film locations invisibly while the last gaps are closing.
   if(gl_InstanceID<${labelCount}){
     float stencil=smoothstep(5.40+.28*turn,6.34+.30*noise,time);
     if(time<7.13){
       pos=mix(point,label,stencil);
       scale=mix(scale,aspect<1.?.70:.36,stencil);
       spinAmount*=1.-stencil;
       z*=1.-stencil;
       printed=0.;
       fade*=1.-smoothstep(6.67,7.13,time);
       pigment=mix(pigment,vec3(1.,.84,.54),stencil);
     }else fade*=smoothstep(7.13,7.64,time);
   }
 }
 vec2 local=(vertex-centerUV)*tileSize;
 local.x*=cos(spinAmount*(.67+depth));
 local.y*=cos(spinAmount*(.91+noise));
 local=spin(spinAmount*(1.-2.*turn))*local*scale;
 pos=(pos+local)/max(.6,1.-z);
 gl_Position=vec4(pos*vec2(2./aspect,-2.),-z,1.);
}
`;

export const glassFragment = `#version 300 es
precision highp float;
in vec2 uv;
in float screenY;
flat in vec3 pigment;
flat in float printed,fade;
uniform float aspect;
uniform sampler2D movie;
out vec4 pixel;
void main(){
 if(fade<.002)discard;
 vec3 image=texture(movie,uv).rgb;
 float mask=aspect<=1.?1.:clamp(min(screenY/.12,(1.-screenY)/.11),0.,1.);
 float alpha=fade*mix(1.,mask,printed);
 pixel=vec4(mix(pigment,image,printed)*alpha,alpha);
}
`;
