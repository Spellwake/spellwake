import { useMemo, useRef, useState } from "react";
import { Model3D } from "@spellwake/stage-3d";
import {
  createDicePreview,
  type CosmeticDice3DSpec,
  type DicePreviewInput,
} from "@spellwake/game-scene";
import * as s from "./dice-preview.css";

const choices = [20, 12, 10, 8, 6, 4, 2] as const;

export function CosmeticDice3D({ spec }: { spec: CosmeticDice3DSpec }) {
  const [sides, select] = useState<DicePreviewInput["sides"]>(20);
  const [result, setResult] = useState("");
  const input = useRef<DicePreviewInput>({
    sides: 20,
    dragX: 0,
    dragY: 0,
    action: 0,
    onResult: setResult,
  });
  const createSubject = useMemo(
    () => () => createDicePreview(spec, input.current),
    [spec],
  );
  const press = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const action = sides === 2 ? "Flip" : "Roll";
  const label = sides === 2 ? "Flip coin" : `Roll D${sides}`;
  function roll() {
    setResult("…");
    input.current.action++;
  }
  return (
    <div className={s.preview}>
      <div className={s.tools}>
        <select
          className={s.choice}
          aria-label="Preview piece"
          value={sides}
          onChange={(event) => {
            const next = choices.find((n) => String(n) === event.target.value)!;
            input.current.sides = next;
            select(next);
            setResult("");
          }}
        >
          {choices.map((n) => (
            <option key={n} value={n}>
              {n === 2 ? "Coin" : `D${n}`}
            </option>
          ))}
        </select>
        <button type="button" className={s.roll} onClick={roll}>
          {action}
        </button>
        <output className={s.result} aria-label="Roll result">
          {result || "—"}
        </output>
      </div>
      <button
        type="button"
        className={s.stage}
        aria-label={label}
        title={`Drag to rotate or click to ${action.toLowerCase()}`}
        onPointerDown={(event) => {
          if (!event.isPrimary || event.button !== 0) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          press.current = { x: event.clientX, y: event.clientY, moved: false };
        }}
        onPointerMove={(event) => {
          const p = press.current;
          if (!p || !event.currentTarget.hasPointerCapture(event.pointerId))
            return;
          const dx = event.clientX - p.x,
            dy = event.clientY - p.y;
          if (!p.moved && Math.hypot(dx, dy) < 6) return;
          p.moved = true;
          p.x = event.clientX;
          p.y = event.clientY;
          input.current.dragX += dx;
          input.current.dragY += dy;
        }}
        onPointerCancel={() => {
          press.current = null;
        }}
        onClick={(event) => {
          if (event.detail === 0 || (press.current && !press.current.moved))
            roll();
          press.current = null;
        }}
      >
        <Model3D
          style={{ position: "absolute", inset: 0, pointerEvents: "none" }}
          subjectKey={`dice-preview:${spec.id}`}
          createSubject={createSubject}
          lighting="dice"
          continuous
          hoverTilt={false}
          exposure={1.15}
        />
      </button>
    </div>
  );
}
