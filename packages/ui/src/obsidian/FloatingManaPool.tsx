import { useEffect, type ReactElement } from "react";
import { RotateCcw } from "lucide-react";
import { manaSymbolDataUrl } from "../cards/mana-symbols";
import * as s from "./obsidian.css";

export type ManaOrbCode = "W" | "U" | "B" | "R" | "G" | "C";

export interface FloatingManaEntry {
  color: ManaOrbCode;
  amount: number;
}

export interface FloatingManaPoolProps {
  mana: readonly FloatingManaEntry[];
  /** When true, displays the circular Undo Mana (Z) button beside the floating orbs. */
  canUndo?: boolean;
  onUndo?: () => void;
  /** Optional hotkey binding (defaults to "z" when canUndo and onUndo are set). */
  bindHotkey?: boolean;
}

const MANA_NAMES: Record<ManaOrbCode, string> = {
  W: "White mana",
  U: "Blue mana",
  B: "Black mana",
  R: "Red mana",
  G: "Green mana",
  C: "Colorless mana",
};

/**
 * Borderless sculpted obsidian-glass-bezel floating mana orbs using the real
 * Scryfall Magic mana symbols, paired with an integrated Undo Mana (Z) button.
 */
export function FloatingManaPool({
  mana,
  canUndo = false,
  onUndo,
  bindHotkey = false,
}: FloatingManaPoolProps): ReactElement | null {
  const active = mana.filter((entry) => entry.amount > 0);

  useEffect(() => {
    if (!bindHotkey || !canUndo || !onUndo) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.key.toLowerCase() !== "z" ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
      ) {
        return;
      }
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      event.preventDefault();
      onUndo();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [bindHotkey, canUndo, onUndo]);

  if (active.length === 0 && !canUndo) return null;

  return (
    <div className={s.manaPoolRow} role="region" aria-label="Floating mana pool">
      {active.map((entry) => {
        const symbolSrc = manaSymbolDataUrl(`{${entry.color}}`);
        return (
          <div
            key={entry.color}
            className={`${s.manaOrb} ${s.manaOrbColor[entry.color]}`}
            role="img"
            aria-label={`${entry.amount} ${MANA_NAMES[entry.color]}`}
          >
            {symbolSrc && (
              <img
                src={symbolSrc}
                alt=""
                aria-hidden="true"
                className={s.manaSymbolImg}
                draggable={false}
              />
            )}
            <span className={s.manaCountBadge} aria-hidden="true">
              {entry.amount}
            </span>
          </div>
        );
      })}
      {canUndo && onUndo && (
        <button
          type="button"
          className={s.undoManaButton}
          onClick={onUndo}
          aria-label="Undo last mana tap (Z)"
          title="Undo mana tap (Z)"
        >
          <RotateCcw size={21} strokeWidth={2.1} aria-hidden="true" />
          <span className={s.undoKeycap} aria-hidden="true">
            Z
          </span>
        </button>
      )}
    </div>
  );
}
