import * as THREE from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";
import {
  buildDice3DAssembly,
  dieLanding,
  type DieSides,
  type CosmeticDice3DSpec,
} from "./cosmetic-dice-3d";

export type DicePreviewInput = {
  sides: DieSides | 2;
  dragX: number;
  dragY: number;
  action: number;
  onResult: (value: string) => void;
};

export async function createDicePreview(
  spec: CosmeticDice3DSpec,
  input: DicePreviewInput,
): Promise<Model3DSubject> {
  const built = buildDice3DAssembly(spec, {
    includePolyhedralSet: true,
    includeLights: false,
  });
  try {
    await built.ready;
  } catch (error) {
    built.dispose();
    throw error;
  }
  const root = new THREE.Group();
  let lastFlick = -1;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
  const start = new THREE.Quaternion(),
    landing = new THREE.Quaternion(),
    spin = new THREE.Quaternion();
  const axis = new THREE.Vector3(),
    front = new THREE.Quaternion().setFromAxisAngle(
      new THREE.Vector3(1, 0, 0),
      Math.PI / 2,
    );
  const rotation = new THREE.Euler();
  let active = 0,
    lastAction = 0,
    spent = 0,
    rolling = false,
    idle = true,
    result = "",
    elapsed = 0;
  return {
    object: root,
    configureCamera: (camera, w, h) => {
      camera.aspect = w / Math.max(1, h);
      camera.fov = 34;
      camera.position.set(0, 0, 4.5 / Math.min(1, camera.aspect));
      camera.lookAt(0, 0, 0);
      camera.updateProjectionMatrix();
    },
    update: (_, __, dt) => {
      const { sides } = input;
      const coin = sides === 2;
      if (active !== sides) {
        active = sides;
        const model = coin ? built.coin! : built[`d${sides}`]!;
        root.clear().add(model);
        root.position.y = 0;
        const radius = coin
          ? 0.42
          : sides === 6
            ? 0.39 * Math.sqrt(3)
            : ({ 4: 0.44, 8: 0.48, 10: 0.48, 12: 0.5, 20: 0.86 } as const)[
                sides
              ];
        root.scale.setScalar(1 / radius);
        if (coin) root.rotation.set(1.32, -0.2, 0);
        else
          root.quaternion
            .copy(front)
            .multiply(dieLanding(sides, sides))
            .premultiply(spin.setFromEuler(rotation.set(0.24, -0.32, 0)));
        idle = true;
        rolling = false;
      }
      if (lastAction !== input.action) {
        lastAction = input.action;
        const value = 1 + Math.floor(Math.random() * sides);
        result = coin ? (value === 1 ? "Heads" : "Tails") : String(value);
        start.copy(root.quaternion);
        landing
          .copy(front)
          .multiply(
            coin
              ? new THREE.Quaternion().setFromAxisAngle(
                  zAxis,
                  value === 1 ? 0 : Math.PI,
                )
              : dieLanding(sides, value),
          );
        axis
          .set(1, coin ? 0.08 : Math.random() - 0.5, coin ? 0.02 : 0.37)
          .normalize();
        rolling = true;
        idle = false;
        spent = 0;
        if (!reduced.matches) built.shake(sides);
      }
      if (rolling) {
        spent += dt;
        const t = reduced.matches ? 1 : Math.min(1, spent / 0.94);
        const ease = 1 - (1 - t) ** 2;
        root.quaternion
          .slerpQuaternions(start, landing, ease)
          .premultiply(spin.setFromAxisAngle(axis, 4 * Math.PI * ease));
        root.position.y = 0.12 * Math.sin(t * Math.PI);
        if (t === 1) {
          rolling = false;
          input.onResult(result);
        }
      } else if (input.dragX || input.dragY) {
        idle = false;
        root.quaternion.premultiply(
          spin.setFromEuler(
            rotation.set(input.dragY * 0.012, input.dragX * 0.012, 0),
          ),
        );
        if (
          !reduced.matches &&
          elapsed - lastFlick > 0.8 &&
          Math.hypot(input.dragX, input.dragY) > 8
        ) {
          lastFlick = elapsed;
          built.shake(sides);
        }
      } else if (idle && !reduced.matches)
        root.rotateOnWorldAxis(yAxis, dt * 0.28);
      input.dragX = input.dragY = 0;
      if (!reduced.matches) elapsed += dt;
      built.animate(elapsed);
    },
    dispose: built.dispose,
  };
}
const zAxis = new THREE.Vector3(0, 0, 1),
  yAxis = new THREE.Vector3(0, 1, 0);
