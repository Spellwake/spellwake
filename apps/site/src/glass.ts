export const glassVertex = `#version 300 es
precision highp float;
layout(location=0) in vec4 shape;
layout(location=1) in vec2 params;
uniform float chapter,aspect;
uniform vec2 extent;
out vec2 uv;
out float edge;
flat out float shine,fade;
mat2 turn(float a){return mat2(cos(a),sin(a),-sin(a),cos(a));}
void main(){
 uv=shape.xy;
 edge=params.y;
 float s=params.x;
 vec2 pivot=(shape.zw-.5)*extent;
 vec3 point=vec3((uv-shape.zw)*extent,0.);
 float delay=.15*length(pivot)+.12*s;
 float t=smoothstep(.018+delay,.75+.17*s,chapter);
 float lift=sin(t*1.571);
 float a=fract(s*71.7)-.5,b=fract(s*39.6)-.5;
 point.yz=turn(5.4*a*t)*point.yz;
 point.xz=turn(6.4*b*t)*point.xz;
 point.xy=turn((s-.35)*2.7*t)*point.xy;
 point.xy+=pivot*(1.+1.35*t)+vec2(.74*a,(b-.51)*.87)*t;
 point.z+=t*(s*1.8-.48);
 float depth=max(.12,1.-point.z);
 shine=pow(max(0.,cos(lift*(7.+s*5.)-2.5)),12.)*lift;
 fade=(1.-smoothstep(.49,1.,t))*(1.-smoothstep(.78,.94,chapter));
 gl_Position=vec4(point.xy*vec2(2./aspect,-2.),point.z*-.06,depth);
}
`;
export const glassFragment = `#version 300 es
precision highp float;
in vec2 uv;
in float edge;
flat in float shine,fade;
uniform float chapter,aspect;
uniform sampler2D movie;
out vec4 pixel;
void main(){
 vec3 image=texture(movie,uv).rgb;
 float rim=1.-smoothstep(0.,fwidth(edge)*1.25,edge);
 vec3 light=mix(vec3(1.,.90,.70),vec3(.88,.52,.24),uv.y);
 float crack=smoothstep(.008,.18,chapter)*(1.-smoothstep(.26,.72,chapter));
 vec3 value=image+light*(shine*.88+crack*rim*.81);
 float border=min(uv.y/.12,(1.-uv.y)/.11);
 float opacity=fade*mix(clamp(border,0.,1.),1.,aspect<=1.?1.:smoothstep(0.,.23,chapter));
 pixel=vec4(value*opacity,opacity);
}
`;
