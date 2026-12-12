import * as T from "three";
import {
  V,
  M,
  X,
  Y,
  Z,
  rot,
  shift,
  pivot,
  smooth,
  peak,
  gate,
  model,
  shadow,
  surface,
  companion,
  loadParts,
} from "./companion";
export const morrow = companion({
  name: "Morrow",
  azimuth: 1.026,
  elevation: 0.176,
  scale: 0.94,
  pick: [0.89, 0.67, 0.946, 0.677],
  async load(base) {
    const data = await loadParts(base, "morrow", 163223, 243471, 43);
    return {
      dispose: data.dispose,
      create(table) {
        const scene = new T.Group();
        const mat = surface(`
 float v=1.-abs(dot(normal,normalize(vViewPosition)));
 if(F.y>.46&&diffuseColor.b>diffuseColor.r*1.14&&diffuseColor.r<.15){
 float f=fract(sin(dot(floor(P*285.),vec3(12.423,3.137,46.9)))*6817.43);
 float band=.5+.5*cos(9.*v+P.z*6.+P.y*2.);
 outgoingLight*=(.298+.086*f)*vec3(.82,.89,1.);
 outgoingLight+=mix(vec3(.047,.016,.112),vec3(.009,.103,.156),band)*(.032+.68*v*v)*(.35+.65*B.x)*(.64+.36*f);
 }
 if(F.z>9.5)outgoingLight+=vec3(.02,.056,.109)*v*v;
 // Preserve the indigo edge in the darker tabletop lighting.
 if(diffuseColor.r<.18&&(F.z<5.5||F.z>7.5)){
   outgoingLight+=vec3(.022,.033,.067)*(.32+.68*B.x)*(.54+.93*v)+.221*diffuseColor.rgb;
 }
 if(F.z>5.5&&F.z<7.5)outgoingLight*=vec3(.49,.285,.135)+step(.1,F.x);
 if(diffuseColor.r>.34&&F.z<5.5)outgoingLight*=.57;
 if(F.y<.4&&F.y>.36)outgoingLight*=.52;
 `);
        const body = new T.Group();
        scene.add(body);
        const { set } = model(body, data, mat);
        const ground = shadow(scene),
          feet = [shadow(scene), shadow(scene)];
        function basis(d: T.Vector3, n: T.Vector3) {
          return new T.Quaternion().setFromRotationMatrix(
            M().makeBasis(d, V().crossVectors(n, d), n),
          );
        }
        const fans: {
          s: number;
          j: number;
          p: T.Vector3;
          rest: T.Quaternion;
        }[] = [];
        for (const s of [-1, 1])
          for (let j = 0; j < 15; j++) {
            const a = 0.241 + 0.078 * j;
            const rest = basis(V(0, -Math.sin(a), -Math.cos(a)), V(s, 0, 0));
            const p = V(s * (0.276 + 0.004 * j), 1.067, 0.087);
            fans.push({ s, j, p, rest: rest.invert() });
          }
        const center = V(0, 0.855, 0),
          neck = V(0, 1.29, 0.281);
        return {
          scene,
          duration: 4.31,
          framing: (a) => [
            3.04 + 2.24 * gate(a, 0.02, 0.742, 3.07, 4.22),
            0.856 + 1.012 * gate(a, 0.02, 0.742, 3.07, 4.22),
          ],
          draw(t, a) {
            const cycle = t % 8.8,
              fly = gate(a, 0.307, 0.973, 2.88, 3.571),
              open = gate(a, 0.146, 0.571, 3.37, 3.981);
            const travel = smooth(0.304, 3.586, a),
              angle = 6.283185 * travel;
            const stance = 1 - gate(a, 0, 0.216, 3.84, 4.303);
            const dip = peak(a, 0.288, 0.131) + 0.79 * peak(a, 3.629, 0.112);
            const phase = 16.48 * (a - 0.479);
            const lift = fly * (0.986 + 0.082 * Math.sin(phase - 0.49));
            const x = 0.531 * (1 - Math.cos(angle)),
              z = 0.957 * Math.sin(angle);
            body.position.set(x, lift, z + (table ? 0 : 0.16 * (1 - fly)));
            const scale = table ? 1 - 0.29 * fly : 1;
            body.scale.setScalar(scale);
            body.rotation.y = Math.atan2(
              0.531 * Math.sin(angle),
              0.957 * Math.cos(angle),
            );
            const preen = gate(cycle, 3.316, 4.024, 5.432, 6.16) * stance;
            const stroke =
              (peak(cycle, 4.327, 0.179) + peak(cycle, 5.002, 0.176)) * stance;
            const breath = 0.009 * Math.sin(t * 3.14);
            const bank = -0.354 * Math.sin(Math.PI * travel);
            const pitch =
              0.52 * fly + 0.154 * dip - 0.071 * peak(a, 3.29, 0.18);
            const spine = shift(0, breath - 0.113 * dip, 0).multiply(
              pivot(center, rot(Z, bank).multiply(rot(X, pitch))),
            );
            set(1, spine);
            const tilt = gate(cycle, 0.839, 1.092, 2.012, 2.263) * stance;
            const look =
              (0.066 * Math.sin(2.11 * t) +
                0.43 * tilt -
                0.407 * gate(cycle, 6.89, 7.12, 7.727, 7.989)) *
              stance;
            const head = spine
              .clone()
              .multiply(shift(0.02 * preen, 0.022 * preen, 0.034 * preen))
              .multiply(
                pivot(
                  neck,
                  rot(
                    Y,
                    look * (1 - preen) +
                      2.36 * preen +
                      0.14 * stroke +
                      0.197 * fly,
                  )
                    .multiply(
                      rot(
                        X,
                        0.052 +
                          0.233 * tilt +
                          0.515 * preen +
                          0.021 * stroke -
                          0.426 * fly,
                      ),
                    )
                    .multiply(rot(Z, 0.236 * tilt - 0.139 * preen)),
                ),
              );
            set(2, head);
            const blink = Math.min(
              1,
              0.19 * preen +
                0.32 * stroke +
                peak(cycle, 2.324, 0.061) +
                peak(cycle, 7.91, 0.068) +
                peak(a, 3.642, 0.072),
            );
            set(
              3,
              spine
                .clone()
                .multiply(
                  pivot(
                    V(0, 0.617, -0.3),
                    rot(
                      X,
                      0.063 * Math.sin(t * 2.6) + 0.133 * tilt - 0.157 * fly,
                    ),
                  ),
                ),
            );
            ground(
              x,
              z,
              0.894 + fly * 0.5,
              0.914 + 0.52 * fly,
              0.79 - 0.55 * fly,
            );
            for (const s of [-1, 1]) {
              const side = s === 1;
              const leg = gate(a, 0.409, 0.826, 3.045, 3.478);
              // Keep each shin attached to the moving hock. Curl the hallux opposite the front toes.
              const hock = V(0.153 * s, 0.361, -0.119),
                ankle = V(0.153 * s, 0.071, 0.076);
              const delta = hock.clone().applyMatrix4(spine).sub(hock);
              const lower = shift(
                delta.x,
                delta.y - breath * (1 - leg),
                delta.z,
              ).multiply(
                pivot(
                  hock,
                  rot(Z, bank).multiply(rot(X, 1.94 * leg - 0.365 * dip)),
                ),
              );
              set(side ? 4 : 5, lower);
              set(
                side ? 40 : 41,
                lower
                  .clone()
                  .multiply(pivot(ankle, rot(X, 0.72 * leg + 0.365 * dip))),
              );
              set(
                side ? 42 : 43,
                lower
                  .clone()
                  .multiply(pivot(ankle, rot(X, -0.71 * leg + 0.365 * dip))),
              );
              feet[side ? 1 : 0]!(
                s * 0.157,
                0.119,
                0.24,
                0.38,
                (1 - fly) * 0.94,
              );
              set(
                side ? 6 : 7,
                head
                  .clone()
                  .multiply(
                    pivot(
                      V(0.211 * s, 1.468, 0.515),
                      M().makeScale(1, 1 - 0.938 * blink, 1),
                    ),
                  ),
              );
              set(side ? 8 : 9, spine);
            }
            for (const { s, j, p, rest } of fans) {
              const phi = -0.126 + 0.099 * j;
              const flap =
                0.232 +
                0.738 *
                  Math.cos(phase - 0.024 * j) *
                  (1 - smooth(3.08, 3.425, a));
              const d = V(
                s * Math.cos(phi) * Math.cos(flap),
                Math.sin(flap) * Math.cos(phi),
                -Math.sin(phi),
              );
              const n = V(-s * Math.sin(flap), Math.cos(flap), 0);
              const q = basis(d, n).multiply(rest);
              const joint = new T.Quaternion().slerp(q, open);
              const fold = pivot(p, M().makeRotationFromQuaternion(joint));
              const ruffle =
                s > 0
                  ? 0.098 *
                    (peak(cycle, 4.391, 0.184) + peak(cycle, 5.068, 0.219)) *
                    stance
                  : 0;
              const wing = spine
                .clone()
                .multiply(pivot(p, rot(X, 0.016 * Math.sin(t * 2.59) + ruffle)))
                .multiply(fold);
              set((s > 0 ? 10 : 25) + j, wing);
            }
          },
        };
      },
    };
  },
});
