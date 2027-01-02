import * as T from "three";
import {
  V,
  X,
  Y,
  Z,
  rot,
  pivot,
  shift,
  model,
  shadow,
  surface,
  companion,
  loadParts,
  gate,
  smooth,
} from "./companion";
import { arc, bump, petActions, ring, slam } from "./pet-motion";
const { duration, beats } = petActions.bracken;

export const bracken = companion({
  name: "Bracken",
  azimuth: 0.341,
  elevation: 0.195,
  scale: 0.82,
  pick: [1.1, 1.14, 1.43, 1.07],
  async load(base) {
    const data = await loadParts(base, "bracken", 153958, 283332, 18);
    return {
      dispose: data.dispose,
      create(table) {
        const scene = new T.Group();
        const ground = shadow(scene, 0x180e12);
        const clock = { value: 0 },
          wake = { value: 0 };
        const finish = surface(
          `
          if (F.z<1.5 || (F.z>6.5 && F.z<7.5))
            outgoingLight+=vec3(1.,.46,.12)*B.y*(.63+wake);
          if(F.z>17.5)outgoingLight+=vec3(.2,.73,.97)*(.31+wake*2.);
          if(F.z>16.5 && F.z<17.5)outgoingLight+=vec3(.08,.62,.83)*wake*exp(-7.*length(P-vec3(-0.7235541,0.8492759,1.5066118)));
          if (F.x>1.4) outgoingLight*=.83+.13*sin(clock*3.8+P.z*13.)+.12*cos(clock*5.)+wake*.73;
          float dust=sin(P.x*191.+sin(P.z*187.))*sin(P.y*217.+cos(P.x*129.));
          outgoingLight*=1.+.074*dust;
        `,
          `
          if(F.z>6.5 && F.z<7.5){
            float u=clamp((P.x+.228)*3.03,0.,1.);
            transformed.z+=u*.064*sin(clock*5.-u*6.);
            transformed.y+=u*.035*cos(clock*4.-u*5.);
          }
        `,
          { clock, wake },
        );
        const compile = finish.onBeforeCompile;
        finish.onBeforeCompile = (shader, renderer) => {
          compile.call(finish, shader, renderer);
          const header = "uniform float clock,wake;\n";
          shader.vertexShader = header + shader.vertexShader;
          shader.fragmentShader = header + shader.fragmentShader;
        };
        const { set } = model(scene, data, finish);
        const sides = [1, -1].map((s, i) => ({
          s,
          i,
          hinge: V(0.682 * s, 0.528, 1.195),
          axis: V(0.352 * s, 0, 0.936).normalize(),
          joint: V(0.382 * s, 0.451, 0.559),
        }));
        const cast = starSpell(scene, table);
        const saddle = V(0, 0.46, -0.14);
        return {
          scene,
          duration,
          trigger: cast.launch,
          framing(age) {
            const sky = gate(age, 0.19, 1.31, 2.72, 3.58);
            return [3.84 + 1.19 * sky, 1.235 + 0.594 * sky];
          },
          draw(time, age) {
            // Wind the wand back, crack it forward, and watch the star go up.
            const gather =
              smooth(0.03, beats.charged, age) - slam(age, 0.76, beats.flick);
            const flick =
              slam(age, 0.78, beats.flick) -
              smooth(1.02, 1.64, age) +
              0.3 * ring(age, beats.flick, 23, 6);
            const follow = gate(age, 0.95, 1.5, 1.95, 2.95);
            const settle = bump(age, beats.burst, 2, 2.5);
            const cheer =
              arc(age, 2.34, 2.56) + 0.7 * arc(age, 2.56, 2.75) + 0.35 * arc(age, 2.75, 2.9);
            const calm = 1 - gate(age, 0, 0.3, 2.9, duration);
            // Between clicks it peers about and tests its big claw.
            const beat = time % 7.6;
            const glance =
              (gate(beat, 3.5, 3.95, 5.15, 5.65) -
                0.7 * gate(beat, 5.5, 5.95, 6.7, 7.2)) * calm;
            const snap =
              (bump(beat, 1.55, 1.82, 1.9) + 0.8 * bump(beat, 1.94, 2.1, 2.17)) * calm;
            const breath =
              0.026 * Math.sin(time * 2.49) -
              0.05 * gather +
              0.026 * flick -
              0.03 * settle +
              0.04 * cheer;
            const roll =
              0.017 * Math.sin(time * 1.92) -
              0.075 * gather +
              0.062 * flick +
              0.032 * settle +
              0.018 * glance;
            clock.value = time;
            wake.value = Math.max(0, 0.59 * gather + flick + 0.56 * settle);
            const shell = shift(0, breath, 0).multiply(
              pivot(
                saddle,
                rot(Z, roll).multiply(
                  rot(
                    X,
                    0.025 * Math.sin(time * 1.42) +
                      0.047 * gather -
                      0.034 * flick,
                  ),
                ),
              ),
            );
            set(1, shell);
            set(7, shell);
            const look =
              0.039 * Math.sin(time * 1.25) -
              0.19 * gather -
              0.13 * follow +
              0.15 * glance;
            const head = shift(
              look * 0.27,
              breath + 0.008 * gather + 0.05 * flick - 0.02 * settle,
              0.03 * follow,
            ).multiply(
              pivot(
                saddle,
                rot(Y, look).multiply(
                  rot(
                    X,
                    0.038 * Math.sin(time * 1.87) +
                      0.015 * gather -
                      0.18 * follow +
                      0.09 * settle,
                  ),
                ),
              ),
            );
            set(2, head);
            set(16, head);
            for (const { s, i, hinge, axis, joint } of sides) {
              set(3 + i, head);
              if (i === 1) {
                const sweep = rot(
                  Y,
                  0.039 * Math.sin(time * 1.73) -
                    0.33 * gather +
                    0.15 * flick +
                    0.05 * follow,
                )
                  .multiply(
                    rot(
                      X,
                      0.027 * Math.cos(time * 1.83) -
                        0.3 * gather -
                        0.17 * flick,
                    ),
                  )
                  .multiply(
                    rot(
                      Z,
                      0.028 * Math.sin(time * 1.63) +
                        0.16 * gather -
                        0.36 * flick,
                    ),
                  );
                const arm = shift(0, breath, 0).multiply(pivot(joint, sweep));
                set(6, arm);
                set(15, arm);
                set(17, arm);
                set(18, arm);
                cast.draw(arm, age);
              } else {
                const yaw =
                  0.062 +
                  0.06 * Math.sin(time * 1.75) +
                  0.17 * gather -
                  0.06 * snap;
                const arm = shift(0, breath, 0).multiply(
                  pivot(
                    joint,
                    rot(Y, yaw).multiply(
                      rot(
                        X,
                        0.04 * Math.cos(time * 2.29) - 0.17 * settle - 0.06 * snap,
                      ),
                    ),
                  ),
                );
                set(5, arm);
                set(
                  14,
                  arm
                    .clone()
                    .multiply(
                      pivot(
                        hinge,
                        rot(
                          axis,
                          0.032 +
                            0.056 * Math.sin(time * 1.87) +
                            0.14 * gather -
                            0.12 * flick +
                            0.17 * snap,
                        ),
                      ),
                    ),
                );
              }
              for (let j = 0; j < 3; j++) {
                const foot = V(
                  s * (1.065 + 0.079 * Math.sin(j * 1.7)),
                  0.013,
                  0.668 - 0.826 * j,
                );
                set(8 + j * 2 + i, pivot(foot, rot(Z, -s * breath * 0.86)));
              }
            }
            ground(0, 0.13, 1.64, 1.56, 0.94);
          },
        };
      },
    };
  },
});

// One additive pass for the star, its flight and the two-stage firework.
function starSpell(scene: T.Group, table: boolean) {
  const seeds: number[] = [];
  const flight = table ? 136 : 322;
  for (let i = 0; i < flight; i++) {
    seeds.push(
      (0.746 * i) / (flight - 1),
      (i * 0.618033989) % 1,
      (i * 0.414213562) % 1,
    );
  }
  // A point at the front of each streamer and a tapering history of its flight.
  const spokes = table ? 26 : 45,
    steps = table ? 9 : 16;
  for (let i = 0; i < spokes; i++) {
    for (let j = 0; j < steps; j++)
      seeds.push(1 + j / (steps - 1), i, (i + 0.5) / spokes);
  }
  // The first few stars flower a second time. The rest burn down into embers.
  for (let i = 0; i < (table ? 6 : 10); i++) {
    const flecks = table ? 9 : 16;
    for (let j = 0; j < flecks; j++) {
      const parent = (table ? 2 : 3) + i * 4;
      seeds.push(3 + j / flecks, parent, (parent + 0.5) / spokes);
    }
  }
  seeds.push(5, 0, 0);
  const geom = new T.BufferGeometry();
  geom.setAttribute("position", new T.Float32BufferAttribute(seeds, 3));
  const tip = { value: V() },
    age = { value: -100 },
    scale = { value: 1 };
  const sky = { value: V() },
    origin = { value: V() },
    phase = { value: 0 };
  const particles = new T.Points(
    geom,
    new T.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      blending: T.AdditiveBlending,
      uniforms: { tip, age, scale, sky, origin, phase },
      vertexShader: `
      uniform float age,scale;
      uniform vec3 tip,sky,origin;
      uniform float phase;
      varying vec3 tint;
      varying float power, rays;
      varying vec2 streak;
      const float tau=6.283185;
      vec3 arch(float t){
        float turn=t*tau*1.32+phase;
        float bell=sin(3.14159*t);
        vec3 curve=vec3(-.24+.084*cos(turn),.14,-.12+.155*sin(turn));
        return mix(origin,sky,t)+bell*curve;
      }
      vec3 flight(vec3 v,float t){
        return sky+v*(1.-exp(-3.6*t))-vec3(0.,.48*t*t,0.);
      }
      void main(){
        float hash=position.y;
        float k=position.x;
        float h=position.z;
        vec3 p=tip;
        float size=.16;
        float charge=smoothstep(.04,.93,age)*(1.-smoothstep(.99,1.52,age));
        power=0.;
        rays=0.;
        streak=vec2(0.);
        vec3 gold=vec3(1.,.49,.095);
        vec3 aqua=vec3(.07,.78,1.);
        tint=mix(aqua,gold,step(.68,hash));
        if(k==0.){
          size=.178+charge*.41;
          power=.67+charge*1.25;
          rays=.54;
        }else if(k<.153){
          float t=clamp((age-hash*.62)/.58,0.,1.);
          float a=tau*(h+t);
          float r=.29*(1.-t);
          p+=vec3(r*cos(a),r*sin(a),r*(hash-.5));
          size=.025+.104*hash;
          rays=1.;
          power=sin(t*3.14159)*1.7;
        }else if(k<.748){
          float u=(k-.153)/.595;
          float t=(age-.91)/.94;
          float v=clamp(t-u*.54,0.,1.);
          float spread=u*u;
          float a=tau*(step(.68,hash)*.5+v*1.53+.09*h);
          float r=(.014+.27*spread)*h+.051*sin(v*3.14159);
          p=arch(v)+vec3(sin(a)*r,cos(a)*r-spread*.21,r*cos(a));
          power=smoothstep(0.,.044,v)*(1.-smoothstep(.961,1.,v))*(1.-u)*1.55;
          size=(.063+.054*hash)*(1.-.6*u);
          rays=step(.898,h);
          if(h>.937){size*=2.6;power*=2.;}
          if(u<.075){size*=1.78;tint=vec3(.51,.92,1.);}
        }else{
          float flash=age-1.85;
          float seed=fract(hash*.278138+.091*phase);
          float theta=hash*2.39996323+phase;
          float z=1.-2.*h;
          vec3 dir=vec3(vec2(cos(theta),sin(theta))*sqrt(1.-z*z),z);
          vec3 vel=dir*(.68+.225*seed);
          float ageStar=flash-.055*seed;
          if(k<2.5){
            float tail=k-1.;
            float t=max(0.,ageStar-min(.28,max(0.,ageStar)*.86)*tail);
            p=flight(vel,t);
            float twinkle=.76+.24*cos(27.*t+hash*13.);
            float fade=1.-smoothstep(.49+.25*seed,1.18+.33*seed,ageStar);
            float live=smoothstep(.0,.065,ageStar)*fade;
            float heat=exp(-5.4*t);
            tint=mix(mix(aqua,vec3(.34,.19,1.),seed*.77),gold,step(.52,seed));
            tint=mix(tint,vec3(1.,.8,.43),.53*tail+.31*heat);
            if(tail<.001){
              size=.122+.078*seed+.078*heat;
              rays=.96;
              power=live*twinkle*2.1;
            }else{
              vec3 tangent=3.6*exp(-3.6*t)*vel-vec3(0.,.96*t,0.);
              vec2 motion=(mat3(modelViewMatrix)*tangent).xy;
              streak=vec2(motion.x,-motion.y);
              size=(.098+.161*heat)*(1.-.44*tail);
              power=live*(1.-tail)*(.67+.33*twinkle)*(1.-smoothstep(.36,.94,ageStar));
            }
          }else if(k<4.5){
            float split=.36+.23*seed;
            float t=ageStar-split;
            float a=(k-3.)*tau+theta;
            float f=fract(13.718*k+hash*.37);
            vec3 scatter=vec3(cos(a),sin(a),sin(7.*a+phase));
            p=flight(vel,split)+scatter*(.093+.194*f)*(1.-exp(-5.2*max(0.,t)))
              +vel*.29*t-vec3(0.,.42*t+.57*t*t,0.);
            float flicker=.28+.72*pow(.5+.5*cos(f*68.+t*23.),2.);
            power=1.92*smoothstep(0.,.043,t)*(1.-smoothstep(.21,.81+.29*f,t))*flicker;
            size=.057+.116*pow(f,3.);
            rays=1.;
            tint=mix(vec3(1.,.79,.28),vec3(1.,.32,.058),smoothstep(.05,.74,t));
          }else{
            p=sky;
            power=2.1*smoothstep(-.06,.023,flash)*(1.-smoothstep(.031,.58,flash));
            size=.84+.67*smoothstep(.0,.31,flash);
            tint=mix(vec3(1.,.9,.55),aqua,smoothstep(.02,.34,flash));
            rays=1.;
          }
        }
        vec4 mv=modelViewMatrix*vec4(p,1.);
        gl_Position=projectionMatrix*mv;
        gl_PointSize=max(1.,size*scale*projectionMatrix[1][1]*.5/max(.01,-mv.z)*length(modelViewMatrix[0].xyz));
        if(power<.001)gl_Position=vec4(2.,2.,2.,1.);
      }
    `,
      fragmentShader: `
      varying vec3 tint;
      varying float power,rays;
      varying vec2 streak;
      void main(){
        vec2 uv=gl_PointCoord*2.-1.;
        vec2 d=abs(uv);
        float q=dot(d,d);
        float core=exp(-q*38.);
        float glow=exp(-q*5.)*.38;
        float star=exp(-d.x*d.y*73.)*max(0.,1.-length(d));
        if(dot(streak,streak)>.00001){
          vec2 axis=normalize(streak);
          float l=dot(uv,axis);
          float w=dot(uv,vec2(-axis.y,axis.x));
          core=exp(-l*l*4.-w*w*78.);
          glow*=.4;
        }
        gl_FragColor=vec4(tint+vec3(.34*core),power*(core+glow+star*rays));
      }
    `,
    }),
  );
  particles.renderOrder = 4;
  particles.frustumCulled = false;
  particles.onBeforeRender = (r) => {
    scale.value = r.domElement.height;
  };
  scene.add(particles);
  let previous = -1;
  return {
    launch() {
      // Sample once. Keep consecutive bursts apart, well above the claw and clear of the roof.
      let angle = Math.random();
      if (previous >= 0) angle = (previous + 0.24 + 0.52 * angle) % 1;
      previous = angle;
      sky.value.set(
        -1.55 + 0.97 * angle,
        2.38 + 0.72 * angle + 0.1 * Math.random(),
        0.31 + 0.34 * Math.random(),
      );
      phase.value = Math.random() * Math.PI * 2;
      age.value = -1;
    },
    draw(matrix: T.Matrix4, t: number) {
      tip.value.set(-0.7235541, 0.8492759, 1.5066118).applyMatrix4(matrix);
      if (age.value < 0.91) origin.value.copy(tip.value);
      age.value = t;
    },
  };
}
