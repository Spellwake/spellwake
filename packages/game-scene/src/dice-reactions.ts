import { Vector3, Vector4 } from "three";
import type { DieSides } from "./cosmetic-dice-3d";

const duration = 2.8;

function uniforms() {
  return {
    reaction: { value: new Vector3(duration, 0, 0) },
    movement: { value: new Vector4(0, 0, 0, 3.65) },
    start: undefined as number | undefined,
  };
}

// A set has one piece of each size. Its materials (including both sides of
// the coin) share a reaction, independent of the other pieces and seats.
export function createDiceReactions(stormglass: boolean) {
  const pieces = new Map<DieSides | 2, ReturnType<typeof uniforms>>();
  function forPiece(sides: DieSides | 2) {
    let state = pieces.get(sides);
    if (!state) {
      state = uniforms();
      pieces.set(sides, state);
    }
    return state;
  }

  function shake(sides: DieSides | 2) {
    const state = forPiece(sides);
    state.reaction.value.set(0, 1, Math.random() * Math.PI * 2);
    state.start = undefined;
  }

  function animate(t: number) {
    let active = false;
    for (const state of pieces.values()) {
      const effect = state.reaction.value;
      if (!effect.y) continue;
      // Start on the first draw, even after a long pause between frames.
      state.start ??= t;
      const age = Math.min(duration, Math.max(0, t - state.start));
      effect.x = age;
      if (age === duration) effect.y = 0;
      else active = true;
      if (stormglass) {
        const decay = Math.exp(-age * 1.55) * effect.y;
        state.movement.value.set(
          Math.sin(age * 10) * 0.65 * decay,
          Math.sin(age * 7) * 0.42 * decay,
          decay,
          3.65 * (1 - decay),
        );
      }
    }
    return active;
  }

  return { forPiece, shake, animate };
}
