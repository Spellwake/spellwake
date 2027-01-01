import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useAtomValue } from "jotai";
import { matchPreferences, readPreferences } from "../../match/table-panels";
import {
  playMatchOneShot,
  preloadMatchSamples,
  warmMatchOneShot,
} from "../../match/match-audio";
import { Model3D } from "@spellwake/stage-3d";
import {
  createDicePreview,
  type CosmeticDice3DSpec,
  type DicePreviewInput,
  type DicePreviewPiece,
} from "@spellwake/game-scene";
import * as s from "./dice-preview.css";

const PIECE_ACTION_LABEL: Readonly<Record<DicePreviewPiece, string>> = {
  d20: "Roll D20",
  d12: "Roll D12",
  d10: "Roll D10",
  d8: "Roll D8",
  d6: "Roll D6",
  d4: "Roll D4",
  coin: "Flip coin",
};

function pointerToNdc(
  el: HTMLElement,
  clientX: number,
  clientY: number,
): { x: number; y: number } | null {
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return null;
  return {
    x: ((clientX - rect.left) / rect.width) * 2 - 1,
    y: 1 - ((clientY - rect.top) / rect.height) * 2,
  };
}

export function CosmeticDice3D({ spec }: { spec: CosmeticDice3DSpec }) {
  const [hoveredPiece, setHoveredPiece] = useState<DicePreviewPiece | null>(null);
  const [dragging, setDragging] = useState(false);
  const rollSeq = useRef(0);

  useEffect(() => {
    preloadMatchSamples([
      "dice-release",
      "dice-contact",
      "dice-settle",
      "coin-release",
      "coin-contact",
      "coin-settle",
    ]);
  }, []);

  const handleHoverChange = useCallback((piece: DicePreviewPiece | null) => {
    setHoveredPiece(piece);
  }, []);

  const input = useRef<DicePreviewInput>({
    dragX: 0,
    dragY: 0,
    rollRequest: null,
    hoverNdc: null,
    onHoverChange: handleHoverChange,
  });
  input.current.onHoverChange = handleHoverChange;
  const { master, effects } = readPreferences(useAtomValue(matchPreferences));
  input.current.onToss = (piece, contact, settle) => {
    playMatchOneShot({ kind: piece === "coin" ? "coin-flip" : "dice-roll", contact, settle }, master * effects / 10000);
  };

  const createSubject = useMemo(
    () => () => createDicePreview(spec, input.current),
    [spec],
  );
  const press = useRef<{ x: number; y: number; moved: boolean } | null>(null);

  const ariaLabel = hoveredPiece
    ? PIECE_ACTION_LABEL[hoveredPiece]
    : "Dice set — click any die to roll or drag to rotate";

  return (
    <div className={s.preview}>
      <button
        type="button"
        className={s.stage}
        data-hover-piece={hoveredPiece ?? undefined}
        data-dragging={dragging ? "true" : undefined}
        aria-label={ariaLabel}
        title={
          hoveredPiece
            ? `${PIECE_ACTION_LABEL[hoveredPiece]} · Drag to rotate`
            : "Click any die to roll · Drag to rotate"
        }
        onPointerDown={(event) => {
          if (!event.isPrimary || event.button !== 0) return;
          warmMatchOneShot((master * effects) / 10000);
          event.currentTarget.setPointerCapture(event.pointerId);
          press.current = { x: event.clientX, y: event.clientY, moved: false };
        }}
        onPointerMove={(event) => {
          const p = press.current;
          if (p && event.currentTarget.hasPointerCapture(event.pointerId)) {
            const dx = event.clientX - p.x;
            const dy = event.clientY - p.y;
            if (!p.moved && Math.hypot(dx, dy) < 6) return;
            if (!p.moved) {
              p.moved = true;
              setDragging(true);
            }
            p.x = event.clientX;
            p.y = event.clientY;
            input.current.dragX += dx;
            input.current.dragY += dy;
            return;
          }
          if (event.pointerType !== "touch") {
            input.current.hoverNdc = pointerToNdc(
              event.currentTarget,
              event.clientX,
              event.clientY,
            );
          }
        }}
        onPointerLeave={() => {
          input.current.hoverNdc = null;
        }}
        onPointerUp={() => {
          setDragging(false);
        }}
        onPointerCancel={() => {
          press.current = null;
          setDragging(false);
        }}
        onClick={(event) => {
          if (event.detail === 0) {
            rollSeq.current += 1;
            input.current.rollRequest = {
              seq: rollSeq.current,
              ndcX: null,
              ndcY: null,
            };
          } else if (press.current && !press.current.moved) {
            const ndc = pointerToNdc(
              event.currentTarget,
              event.clientX,
              event.clientY,
            );
            if (ndc) {
              rollSeq.current += 1;
              input.current.rollRequest = {
                seq: rollSeq.current,
                ndcX: ndc.x,
                ndcY: ndc.y,
              };
            }
          }
          press.current = null;
          setDragging(false);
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
