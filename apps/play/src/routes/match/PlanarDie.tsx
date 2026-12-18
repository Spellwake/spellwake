import { useEffect, useId, useRef } from "react";
import { createPlanarDie, mountPlanarDie, type PlanarOutcome } from "@spellwake/game-scene";
import { Model3D } from "@spellwake/stage-3d";
import * as s from "./planar-die.css";

type Props = { outcome: PlanarOutcome | null; roll: number; fast: boolean };

export function PlanarDie({ outcome, roll, fast }: Props) {
  const id = useId();
  const canvas = useRef<HTMLCanvasElement>(null);
  const die = useRef<ReturnType<typeof mountPlanarDie> | null>(null);
  useEffect(() => {
    const current = mountPlanarDie(canvas.current!, id);
    die.current = current;
    return () => {
      current.dispose();
      die.current = null;
    };
  }, [id]);
  useEffect(() => die.current?.update(outcome, roll, fast), [outcome, roll, fast, id]);
  return <canvas ref={canvas} className={s.die} aria-hidden="true" />;
}

export function PlanarDieInspector({ outcome, roll }: Omit<Props, "fast">) {
  return (
    <div className={s.inspect}>
      <Model3D
        subjectKey={`planar:${outcome}:${roll}`}
        createSubject={async () => {
          const die = createPlanarDie(outcome, roll);
          await die.ready;
          return die;
        }}
        lighting="dice" orbit hoverTilt={false}
        ariaLabel="Planar die. Drag to rotate."
      />
      <span>Four blank faces, one Planeswalk and one Chaos.</span>
    </div>
  );
}
