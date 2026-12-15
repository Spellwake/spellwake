// Composite only the part of the live frame touched by the pointer. The
// native video keeps decoding and playing behind this transparent pass.
export const inkFragment = `#version 300 es
precision highp float;
in vec2 uv;
uniform float aspect,clockTime;
uniform vec2 extent;
uniform vec3 pointer[6];
uniform sampler2D movie;
out vec4 pixel;
float luma(vec2 p){return dot(texture(movie,p).rgb,vec3(.299,.587,.114));}
vec2 sobel(vec2 p,vec2 stepUV){
 vec2 x=vec2(stepUV.x,0.),y=vec2(0.,stepUV.y);
 float tl=luma(p-x-y),tr=luma(p+x-y),bl=luma(p-x+y),br=luma(p+x+y);
 float a=br-tl,b=tr-bl;
 return vec2(a+b+2.*(luma(p+x)-luma(p-x)),a-b+2.*(luma(p+y)-luma(p-y)));
}
void main(){
 vec2 p=(uv-.5)*vec2(aspect,-1.);
 vec2 lookup=p/extent+.5;
 if(lookup.y<0.||lookup.y>1.)discard;
 float reach=min(.208,extent.y*.53);
 float f=0.;
 for(int i=0;i<6;i++){
   vec2 d=p-pointer[i].xy;
   float dist=length(d)/reach;
   f=max(f,(1.-smoothstep(.18,1.,dist))*min(1.,pointer[i].z));
 }
 if(f<.002)discard;
 vec2 px=1./vec2(textureSize(movie,0));
 vec2 xy=lookup/px;
 float t=clockTime;
 vec2 fiber=vec2(sin(xy.y*.24+t*2.),cos(xy.x*.19-t*1.8));
 vec2 grad=sobel(lookup+px*.33*fiber,px*.81);
 float edge=length(grad);
 float wide=length(sobel(lookup+px*.67*fiber,px*2.36));
 float shade=luma(lookup);
 float hatch=sin((xy.x*.68+xy.y*.83)+shade*8.+.68*fiber.x-t*1.6);
 float thread=pow(.5+.5*hatch,9.)*shade;
 float running=pow(.5+.5*cos(xy.x*.054+xy.y*.069-t*4.),5.);
 float stroke=smoothstep(.06,.82,edge)*(.70+.3*running)+.27*smoothstep(.14,.98,wide);
 vec3 ink=vec3(.028,.023,.021)+vec3(.105,.071,.036)*shade;
 ink+=vec3(.69,.41,.19)*thread*.59;
 ink+=mix(vec3(.87,.43,.14),vec3(1.,.86,.58),smoothstep(.04,1.3,edge))*stroke;
 float weight=smoothstep(.0,.77,f);
 float mask=aspect<=1.?1.:clamp(min(lookup.y/.12,(1.-lookup.y)/.11),0.,1.);
 float a=weight*mask;
 pixel=vec4(ink*a,a);
}
`;
