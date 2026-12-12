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
    const data = await loadParts(base, "morrow", 177508, 260771, 43);
    return {
      dispose: data.dispose,
      create(table) {
        const scene = new T.Group();
        const mat = surface(`
 float v=1.-abs(dot(normal,normalize(vViewPosition)));
 if(F.y>.46&&diffuseColor.b>diffuseColor.r*1.14&&diffuseColor.r<.15){
 float f=fract(sin(dot(floor(P*285.),vec3(12.423,3.137,46.9)))*6817.43);
 float band=.5+.5*cos(9.*v+P.z*6.+P.y*2.);
 outgoingLight*=(.263+.083*f)*vec3(.82,.89,1.);
 outgoingLight+=mix(vec3(.047,.016,.112),vec3(.009,.103,.156),band)*(.032+.68*v*v)*(.35+.65*B.x)*(.64+.36*f);
 }
 if(abs(F.z-2.)<.5&&F.y>.46) outgoingLight+=vec3(.009,.016,.029)*B.x*(.39+v);
 if(abs(F.z-2.)<.5&&F.y>.43&&F.y<.46){
   float grain=fract(542.37*sin(dot(floor(P*334.),vec3(32.,6.,22.))));
   float edge=smoothstep(.566,.814,P.z+.014*grain+.018*sin(157.*abs(P.x)+P.y*112.));
   outgoingLight*=mix(.235,.636,edge)*(.976+.024*grain);
 }
 if(F.z>9.5)outgoingLight+=vec3(.02,.056,.109)*v*v;
 // Preserve the indigo edge in the darker tabletop lighting.
 if(F.y>.46&&diffuseColor.r<.18&&(F.z<5.5||F.z>7.5)){
   outgoingLight+=vec3(.022,.033,.067)*(.32+.68*B.x)*(.54+.93*v)+.221*diffuseColor.rgb;
 }

 if(F.z>5.5&&F.z<7.5)outgoingLight*=vec3(.51,.39,.28)+step(.1,F.x);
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
        const ends = [
          [0.542, -1.11],
          [0.484, -1.126],
          [0.447, -1.07],
          [0.441, -0.965],
          [0.448, -0.875],
          [0.457, -0.794],
          [0.481, -0.716],
          [0.49, -0.634],
          [0.502, -0.538],
          [0.516, -0.454],
          [0.549, -0.358],
          [0.591, -0.283],
          [0.642, -0.201],
          [0.701, -0.135],
          [0.756, -0.069],
        ] as const;
        for (const s of [-1, 1])
          for (let j = 0; j < ends.length; j++) {
            const [height, depth] = ends[j]!;
            const a = Math.atan2(1.044 - height, 0.154 - depth);
            const rest = basis(V(0, -Math.sin(a), -Math.cos(a)), V(s, 0, 0));
            const p = V(s * 0.265, 1.044, 0.154);
            fans.push({ s, j, p, rest: rest.invert() });
          }
        const center = V(0, 0.855, 0),
          neck = V(0, 1.29, 0.281);

        return {
          scene,
          duration: 4.31,
          framing: (a) => {
            const view = gate(a, 0.02, 0.742, 3.07, 4.22);
            return [3.08 + 2.58 * view, 0.856 + 0.996 * view];
          },
          draw(t, a) {
            // Center the orbit in the picker while keeping the tabletop anchored to the seat.
            if (!table) {
              const view = gate(a, 0.02, 0.742, 3.07, 4.22);
              scene.position.x = -0.48 * view;
              scene.position.z = 0.203 * (1 - view);
            }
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
            body.position.set(x, lift, z);
            body.scale.setScalar(table ? 1 - 0.29 * fly : 1);
            body.rotation.y = Math.atan2(
              0.531 * Math.sin(angle),
              0.957 * Math.cos(angle),
            );
            // A click can interrupt a preen. Unwind into takeoff and wait for a full beat after landing.
            const grounded =
              a < 0 || a - cycle + 3.16 > 4.31 ? 1 : 1 - smooth(0, 0.49, a);
            const preen = gate(cycle, 3.18, 4.12, 5.365, 6.19) * grounded;
            const gather = gate(cycle, 3.12, 3.64, 5.71, 6.26) * grounded;
            const tuck = gate(cycle, 3.7, 4.27, 5.19, 5.73) * grounded;
            const stroke =
              (peak(cycle, 4.332, 0.155) + 0.945 * peak(cycle, 5.048, 0.176)) *
              tuck;
            const brush =
              gate(cycle, 4.24, 4.47, 4.49, 4.73) * tuck +
              0.84 * gate(cycle, 4.94, 5.16, 5.2, 5.45) * tuck;
            const breath = 0.009 * Math.sin(t * 3.14);
            const bank = -0.354 * Math.sin(Math.PI * travel);
            const pitch =
              0.52 * fly + 0.154 * dip - 0.071 * peak(a, 3.29, 0.18);
            const spine = shift(0, breath - 0.107 * dip, 0).multiply(
              pivot(center, rot(Z, bank).multiply(rot(X, pitch))),
            );
            set(1, spine);
            const tilt = gate(cycle, 0.839, 1.092, 2.012, 2.263) * stance;
            const look =
              (0.066 * Math.sin(2.11 * t) +
                0.43 * tilt -
                0.407 * gate(cycle, 6.89, 7.12, 7.727, 7.989)) *
              stance;
            // Translate the skull on a neck arc, then rotate around the head's own centre.
            const skull = V(0, 1.445, 0.328);
            const yaw =
              look * (1 - preen) +
              2.315 * preen +
              0.144 * brush +
              0.007 * stroke +
              0.197 * fly;
            const nod =
              0.052 +
              0.233 * tilt -
              0.051 * gather +
              0.541 * tuck +
              0.196 * stroke -
              0.426 * fly;
            const ear = 0.236 * tilt + 0.285 * tuck + 0.026 * brush;
            const rotate = rot(Y, yaw)
              .multiply(rot(X, nod))
              .multiply(rot(Z, ear));
            const joint = neck.clone().lerp(skull, gather);
            const arc = shift(
              0.184 * preen + 0.023 * Math.sin(Math.PI * preen) + 0.003 * tuck,
              0.077 * gather - 0.022 * tuck,
              -0.105 * preen - 0.036 * brush,
            );
            const head = spine
              .clone()
              .multiply(arc)
              .multiply(pivot(joint, rotate));
            set(2, head);
            const blink = Math.min(
              1,
              0.035 * tuck +
                0.1 * stroke +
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
              const hock = V(0.153 * s, 0.361, -0.119),
                ankle = V(0.153 * s, 0.071, side ? 0.112 : 0.02);
              const delta = hock.clone().applyMatrix4(spine).sub(hock);
              const lower = shift(
                delta.x,
                delta.y - breath * (1 - leg),
                delta.z,
              ).multiply(
                pivot(
                  hock,
                  rot(Z, bank).multiply(
                    rot(X, 1.94 * leg - (side ? 0.31 : 0.44) * dip),
                  ),
                ),
              );
              set(side ? 4 : 5, lower);
              set(
                side ? 40 : 41,
                lower
                  .clone()
                  .multiply(
                    pivot(
                      ankle,
                      rot(X, 0.72 * leg + (side ? 0.31 : 0.44) * dip),
                    ),
                  ),
              );
              set(
                side ? 42 : 43,
                lower
                  .clone()
                  .multiply(
                    pivot(
                      ankle,
                      rot(X, -0.71 * leg + (side ? 0.31 : 0.44) * dip),
                    ),
                  ),
              );
              feet[side ? 1 : 0]!(
                s * 0.157,
                side ? 0.155 : 0.063,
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
                      V(0.207 * s, 1.466, 0.493),
                      M().makeScale(1, 1 - 0.938 * blink, 1),
                    ),
                  ),
              );
              set(side ? 8 : 9, spine);
            }
            for (const { s, j, p, rest } of fans) {
              const phi = -0.126 + 0.099 * j;
              const flap =
                0.215 +
                0.746 *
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
                  ? 0.034 * tuck +
                    0.065 *
                      (peak(cycle, 4.4, 0.19) + peak(cycle, 5.12, 0.21)) *
                      tuck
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
