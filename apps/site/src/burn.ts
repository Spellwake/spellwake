import { burnSeconds, trailCapacity } from "./trail";

// Each pointer sample expands into the adjoining film, then retreats. Depth
// keeps only the furthest front at crossings, so strokes share a single edge.
export const burnVertex = `#version 300 es
precision highp float;
uniform vec3 ignitions[${trailCapacity}];
uniform float clockTime,aspect,burnRadius;
out vec2 offset;
flat out float age;
void main(){
 vec3 point=ignitions[gl_InstanceID];
 age=(clockTime-point.z)/${burnSeconds};
 offset=(vec2(gl_VertexID & 1,gl_VertexID >> 1)*2.-1.)*1.88;
 vec2 pos=point.xy+offset*burnRadius;
 gl_Position=age>=1. || age<0. ? vec4(2.,2.,0.,1.) : vec4(pos*vec2(2./aspect,-2.),0.,1.);
}
`;

export const burnFragment = `#version 300 es
precision highp float;
in vec2 offset;
flat in float age;
out vec4 field;
void main(){
 float spread=1.-pow(max(0.,1.-age/.34),2.65);
 float cooling=smoothstep(.43,.995,age);
 vec2 d=offset;
 d.y=(d.y+.095*spread)*.94;
 float radius=.81*spread-1.23*cooling;
 float distanceToEdge=radius-length(d);
 if(distanceToEdge<-.8)discard;
 float hot=smoothstep(0.,.035,age)*(1.-smoothstep(.75,.955,age));
 gl_FragDepth=.5+.6*distanceToEdge;
 field=vec4(gl_FragDepth,hot,1.-cooling,1.);
}
`;

const paper = `
float hashCell(vec2 p){
 vec3 v=fract(p.xyx*vec3(.1031,.1030,.0973));
 v+=dot(v,v.yzx+33.33);
 return fract((v.x+v.y)*v.z);
}
float paperNoise(vec2 p){
 vec2 i=floor(p),f=fract(p);
 f=f*f*(3.-2.*f);
 return mix(mix(hashCell(i),hashCell(i+vec2(1,0)),f.x),
            mix(hashCell(i+vec2(0,1)),hashCell(i+1.),f.x),f.y);
}
`;

// Leave the last part of the chapter for the card fan to settle.
export const SCROLL_BURN_END = 0.82;

// The same signed distance drives the scorched film and its rising embers.
// Position the front in the visible picture, even when the video is letterboxed.
// The paper pattern is fixed so reversing a scroll retraces the same edge.
export const scrollBurnFragment = `#version 300 es
precision highp float;
in vec2 uv;
uniform float chapter,burnRadius;
uniform vec2 extent;
out vec4 field;
${paper}
void main(){
 float height=min(1.,extent.y);
 vec2 sheet=vec2(uv.x,.5+(.5-uv.y)/height);
 float progress=clamp(chapter/${SCROLL_BURN_END},0.,1.);
 // Uneven ignition along the lower edge. The taller tongues reach the title first.
 float reach=.076*cos((sheet.x-.32)*6.283);
 reach+=.185*(paperNoise(sheet*vec2(5.4,3.8)+vec2(11.05,3.2))-.5);
 reach+=.091*(paperNoise(sheet*vec2(13.,8.)+vec2(6.8,4.6))-.5);
 float front=1.10-1.30*progress-.31*smoothstep(.81,1.,progress);
 float distanceToEdge=(sheet.y+reach-front)*height/burnRadius;
 gl_FragDepth=clamp(.5+.6*distanceToEdge,0.,1.);
 field=vec4(gl_FragDepth,smoothstep(0.,.066,progress),1.,1.);
}
`;

// Spatial noise is fixed to the film. Only the flames and embers move through
// it, so dragging across overlapping samples never produces a row of circles.
export const burnField = `
uniform sampler2D heatMap;
uniform float burning,burnRadius;
${paper}
vec3 burnAt(vec2 p){
 vec3 data=textureLod(heatMap,.5+p*vec2(1./aspect,-1.),0.).rgb;
 return vec3((data.r-.5)/.6,data.gb);
}
float fibers(vec2 q){
 vec2 p=q+vec2(15.32,7.96);
 return .41*(paperNoise(p*3.1)-.5)+.19*(paperNoise(p*8.6)-.5)
       +.083*(paperNoise(p*23.5)-.5)+.038*(paperNoise(p*58.)-.5);
}
`;

export const burningFilm = `
vec4 scorch(vec2 p, vec3 image, float grain){
 // Flames can rise past the top of a letterboxed frame. Keep the movie
 // and the scorched paper confined to the actual picture.
 float above=(-.5*extent.y-p.y)/burnRadius;
 float sheet=step(above,0.);
 vec4 original=vec4(image,1.)*sheet;
 vec3 field=burnAt(p);
 if(field.x<-.65 || field.y<.001)return original;
 vec2 q=p/burnRadius;
 float edge=field.x+fibers(q)+.022*(grain-.5);
 if(edge>.5)return original*(1.-field.y);
 if(edge<-.47)return original;

 // Hot air carries a wavering image of the glowing boundary upwards.
 float t=clockTime;
 float wind=paperNoise(q*vec2(4.8,2.8)+vec2(.38,1.83)*t)-.5;
 vec2 plume=q+vec2(.33*wind,t*1.32);
 float fire=.58*paperNoise(plume*vec2(8.,3.))+.28*paperNoise(plume*vec2(17.,7.))
            +.14*paperNoise(plume*vec2(33.,15.));
 float flicker=smoothstep(.24,.82,fire);
 float heat=field.y;
 float rise=(.055+.42*flicker*flicker)*field.z;
 vec2 below=vec2(wind*rise*.68,rise);
 float source=burnAt(p+below*burnRadius).x+fibers(q+below);
 float flame=exp(-abs(source)*13.)*flicker*field.z;
 flame*=(1.-smoothstep(.23,.49,abs(edge)))*(1.-smoothstep(.0,.035,above-rise));

 float intact=sheet*smoothstep(-.012,.012,-edge);
 float coal=paperNoise(q*37.+wind*.13);
 float charred=smoothstep(-.20,-.015,edge+.069*(coal-.5));
 vec3 ash=mix(vec3(.042,.013,.009),vec3(.19,.052,.012),coal*coal);
 vec3 film=mix(image,ash,charred*heat);
 float temp=.52+.51*flicker+.29*(coal-.5);
 float rim=exp(-abs(edge)*46.)*temp*(1.-smoothstep(.0,.06,above));
 float halo=exp(-abs(edge)*10.)*temp*(1.-smoothstep(.0,.15,above));
 vec3 light=vec3(1.,.185,.015)*halo*.83+
            vec3(1.,.7,.22)*rim*1.48+
            vec3(1.,.32,.035)*flame*1.42;
 float alpha=max(intact,clamp(rim*1.35+.65*halo+flame,0.,1.));
 return mix(original,vec4(film*intact+light,alpha),heat);
}
`;
