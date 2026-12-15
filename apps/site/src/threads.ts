// The strand pass and the final surface use the same position and scale. The
// SVG has transparent margins, including the narrow gap between the ribbons.
const markSpace = `
uniform sampler2D logo;
uniform vec3 pointer[6];
vec2 origin(float endMode){
 return vec2(0.,mix(-.008,aspect<1.?-.22:-.23,endMode));
}
float markSize(float t, float endMode){
 float opening=min(.61,aspect*.91)*(1.-.21*smoothstep(4.39,4.68,t));
 return mix(opening,min(.315,aspect*.465),endMode);
}
vec2 markUV(vec2 local){
 vec2 dims=vec2(textureSize(logo,0));
 return .5+local*vec2(dims.y/dims.x,1.);
}
float pull(vec2 delta,float size,float intensity){
 return intensity*exp(-dot(delta,delta)/(size*size*.052));
}
`;

export const strandVertex = `#version 300 es
precision highp float;
layout(location=0) in vec4 targets;
layout(location=1) in vec4 strand;
uniform float time, clockTime, aspect, chapter, finish;
uniform vec2 extent;
${markSpace}
out vec4 color;
float hash(float n){return fract(sin(n*782.53)*4375.23);}
vec2 polar(float a){return vec2(cos(a),sin(a));}
mat2 spin(float a){return mat2(cos(a),sin(a),-sin(a),cos(a));}
void main(){
 float s=strand.x,u=strand.y, side=strand.z;
 float a=hash(s+1.), b=hash(s+2.), c=hash(s+3.), d=hash(s+4.);
 float seed=s*6.28318;
 float f=sin(u*3.14159);
 float endMode=step(2.,chapter);
 float t=mix(time,4.35,endMode);
 float size=markSize(t,endMode);
 vec2 home=targets.xy*size;
 float stream=1.-smoothstep(-.24,1.52+s*.8,t-.42*u);
 float wind=sin(u*3.4+seed*3.+clockTime*1.6);
 // One bundle loosens first. A second wave follows and the spring settles.
 float toss=smoothstep(1.79,2.40,t-.25*a-.23*u)*(1.-smoothstep(2.47,3.77,t-.31*b-.23*u));
 toss*=smoothstep(.12,.95,a)*(.35+.65*c);
 float burn=smoothstep(.32,3.96,t-.38*s);
 float burst=smoothstep(4.62,5.72,t-.18*b-.28*u);
 float landing=smoothstep(5.0,6.20+.43*c,t-.225*u-.16*b);
 float disperse=1.-finish;
 float slip=stream+toss;
 vec2 local=home;
 float z=(.5-b)*.16*size+stream*(.42-1.8*d)+toss*(a-.35);
 // Bundles have common direction, but each strand has its own flight radius.
 float family=floor(s*13.)/13.;
 float angle=family*6.283+1.65*stream+toss*(1.82+wind*.48)+.45*wind+.08*(c-.5);
 float radius=(.13+.99*b)*(1.04*stream+.7*toss);
 local=spin(slip*(1.-side*2.)*1.3)*local+radius*polar(angle+.54*u*slip);
 local+=polar(seed+sin(clockTime*1.3+u*3.))*size*(.0018+slip*.062);
 local/=max(.35,1.-z);
 // A fast radial release bends in depth before the threads find the frame.
 vec2 flight=polar(seed+(.38*burst+.04)*wind+(.14+.2*a)*u);
 float zFly=burst*(.31+.46*d);
 vec2 farPoint=flight*(.14+.58*a)*max(1.,aspect*.65)/max(.27,1.-zFly);
 vec2 pos=mix(local,farPoint,burst);
 vec2 destination=targets.zw*extent;
 pos=mix(pos,destination,landing);
 pos+=polar(seed+2.3*u)*.043*sin(landing*3.14159);
 if(endMode>.5){
  pos=home+polar(seed+disperse*1.9+u*.42)*disperse*(.7+1.5*c);
 }
 pos+=origin(endMode);
 // Sample recent pointer positions for an elastic wake even on faster swipes.
 float hit=0.;
 for(int i=0;i<6;i++){
   vec2 delta=pos-pointer[i].xy;
   float l=length(delta);
   float force=pull(delta,size,pointer[i].z);
   float k=max(0.,force-hit);
   hit=max(hit,force);
   // Give each strand its own reach so the wake separates into fibers.
   float bend=.40+.20*sin(clockTime*3.+seed)+.48*(a-.5);
   pos+=spin(bend)*delta/(l+.005)*k*size*(.08+.23*d);
 }
 float spill=smoothstep(.86,.995,b);
 float wisp=spill*(1.-smoothstep(4.3,4.81,t))*smoothstep(.1,1.,t);
 pos+=wisp*polar(seed+u+clockTime*.34)*(.012+.15*a)*size;
 // Each filament carries the pigment from the point where it belongs.
 vec4 dye=textureLod(logo,markUV(targets.xy),0.);
 vec3 hue=mix(vec3(.94,.62,.30),dye.rgb/max(dye.a,.001),smoothstep(.04,.85,dye.a));
 float flicker=.5+.5*sin(15.*s+u*4.-clockTime*2.6);
 float sheen=pow(flicker,7.);
 float flare=smoothstep(4.4,4.7,t)*(1.-smoothstep(4.71,5.65,t));
 vec3 light=mix(vec3(.21,.18,.16),hue*vec3(.97,.82,.78),burn);
 light=mix(light,vec3(1.,.89,.67),min(1.,sheen*.51+hit*.16+flare*.65));
 light=mix(light,hue*(.71+.36*strand.w),landing);
 float alpha=mix(.27,.056,smoothstep(0.,.45,b));
 alpha*=.74+.63*flicker;
 alpha*=.32+.71*burn+slip*1.06+hit*.20+burst*1.24;
 alpha*=1.-burst*(1.-landing)*.43;
 alpha=mix(alpha,.26+.24*strand.w,landing);
 alpha*=smoothstep(-.16,.65,t-.23*s)*(1.-smoothstep(7.22,8.25,t-.12*b));
 alpha*=mix(1.,finish*.72,endMode);
 alpha*=mix(.38,1.,f)*(1.-wisp*.81);
 if(chapter>0.&&endMode<.5){
  // Short traces of the original deal pulled free by the breaking glass.
  float h=smoothstep(.04,.84,chapter);
  pos=destination+flight*h*(.25+b*.68)+vec2(0.,-.54*h);
  alpha=.32*sin(h*3.14159)*f*step(.82,a);
 }
 if(chapter>2.12&&chapter<2.88){
   float v=smoothstep(2.12,2.88,chapter);
   float travel=smoothstep(0.,1.,v+(s-.5)*.15);
   float ringRadius=aspect<=1.?min(.58*aspect,.35)*.39:min(.30*aspect,.50)*.39;
   vec2 start=aspect<=1.?vec2(0.,-.154):vec2(-.21*aspect,0.);
   vec2 end=aspect<=1.?vec2(0.,-.169):vec2(.218*aspect,0.);
   float q=seed+(u-.5)*.4+travel*3.3;
   pos=mix(start,end,travel)+polar(q)*(ringRadius+(a-.5)*.048);
   pos+=vec2((b-.5)*.28,-.3*sin(a*5.+u*.8))*sin(travel*3.14159);
   alpha=step(.75,d)*sin(v*3.14159)*(.07+.28*sheen)*f;
   light=mix(hue,vec3(1.,.85,.59),sheen);
 }
 color=vec4(light*alpha,alpha);
 gl_Position=vec4(pos*vec2(2./aspect,-2.),0.,1.);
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
uniform float time,clockTime,aspect,chapter,finish;
uniform sampler2D lines,glow;
${markSpace}
out vec4 pixel;
float hash(vec2 p){ vec3 a=fract(p.xyx*vec3(.1031,.11369,.13787));a+=dot(a,a.yzx+19.19);return fract((a.x+a.y)*a.z); }
float dust(vec2 p,float grid,float rate){
 vec2 g=(p+vec2(.003,rate)*clockTime)*grid;
 vec2 i=floor(g); float r=hash(i);
 vec2 q=fract(g)-.1-.8*vec2(r,hash(i+31.));
 float d=dot(q,q);
 return smoothstep(.70,1.,r)*(.6+.4*sin(42.*r+clockTime*1.7))*(.00043/(.00042+d));
}
void main(){
 vec3 line=texture(lines,uv).rgb;
 vec3 bloom=texture(glow,uv).rgb;
 float endMode=step(2.,chapter);
 vec2 point=(uv-.5)*vec2(aspect,-1.);
 vec2 p=point-origin(endMode);
 float t=mix(time,4.35,endMode);
 float r=length(p);
 float hot=smoothstep(4.42,4.77,t)*(1.-smoothstep(4.78,5.66,t));
 float field=(1.-smoothstep(6.5,8.22,t))*mix(1.,finish,endMode);
 field*=1.-smoothstep(0.,.1,chapter)*(1.-endMode);
 vec3 tint=mix(vec3(1.,.76,.50),vec3(.78,.38,.13),smoothstep(-.22,.26,p.y));
 float mist=exp(-r*r*13.)*(.082+.019*sin(clockTime*1.9));
 float stars=dust(p,21.,.014)+.32*dust(p+1.,37.,.009);
 vec3 air=(tint*mist+stars*(tint+.24)+vec3(1.,.76,.42)*hot*exp(-r*6.)*.63)*field;

 // Along each ribbon the loose threads draw tight into the actual mark.
 // A moving pointer unravels only the area that its wake touches.
 float size=markSize(t,endMode);
 vec2 local=p/size;
 float sweep=t-.31*local.y;
 float settle=smoothstep(3.46,3.99,sweep)*(1.-smoothstep(4.45,4.79,t));
 settle*=mix(1.,smoothstep(.93,1.,finish),endMode);
 if(settle>0.){
  float force=0.;
  for(int i=0;i<6;i++)force=max(force,pull(point-pointer[i].xy,size,pointer[i].z));
  settle*=1.-smoothstep(.025,.33,force);
 }
 // Compress the brightest overlaps so the amber stays visible at release.
 vec3 rgb=(line*1.02+bloom*.85)*(1.-.985*settle)+air;
 vec3 knee=vec3(.70,.57,.38);
 vec3 span=vec3(.33,.36,.36);
 rgb=min(knee,rgb)+span*(1.-exp(-max(rgb-knee,0.)/span));
 float a=min(1.,max(max(rgb.r,rgb.g),rgb.b));
 vec4 paint=texture(logo,markUV(local));
 pixel=mix(vec4(rgb,a),vec4(paint.rgb/max(paint.a,.001),1.),settle*paint.a);
}
`;
