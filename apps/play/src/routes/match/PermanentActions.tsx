import { useEffect, useRef, type ReactElement } from "react";
import { manaSymbolUrl } from "@spellwake/card-renderer/mana-symbols";
import type { PlayerDecision } from "@spellwake/application-contracts";
import { manaSymbols } from "../../match/seat-counters";
import { manaSectors, manaWheelPosition } from "../../match/mana-wheel";
import { useAnchors } from "./anchors";
import * as s from "./permanent-actions.css";

type Choice = { handle: string; label: string; symbol: string };

/** Preserve option handles, including for restricted color choices. Unknown
 * labels stay in the normal decision UI instead of guessing a color. */
export function colorChoices(
  decision: PlayerDecision | undefined,
): Choice[] | null {
  if (decision?.kind !== "mana-color" || decision.domain.kind !== "options")
    return null;
  const result: Choice[] = [];
  for (const { label, handle } of decision.domain.options) {
    const mana = Object.values(manaSymbols).find(
      (item) => item.label.toLowerCase() === label.toLowerCase() + " mana",
    );
    if (!mana) return null;
    result.push({ label, handle, symbol: mana.symbol });
  }
  return result.length && result.length <= 6 ? result : null;
}

const tap = manaSymbolUrl("{T}");

type PermanentActionsProps = {
  source: string | null;
  origin: DOMRect | null;
  actions: {
    kind: "color";
    options: readonly Choice[];
    choose: (option: string) => void;
  };
  pending: boolean;
  follow: string;
};

/** The engine has already accepted the ability and now requires a color. */
export function PermanentActions({
  source, origin, actions, pending, follow,
}: PermanentActionsProps): ReactElement {
  const { options } = actions;
  const root = useRef<HTMLDivElement>(null);
  const name = "card:" + source;
  const { rects, width, height } = useAnchors(
    root,
    source ? [name] : [],
    follow,
  );
  const rect = rects.get(name) ?? origin;
  useEffect(() => {
    const el = root.current;
    const previous = document.activeElement;
    el?.querySelector("button")?.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected)
        previous.focus({ preventScroll: true });
    };
  }, [source]);
  return (
    <div
      ref={root}
      className={s.layer}
      onContextMenu={(event) => event.preventDefault()}
      onKeyDown={(event) => {
        if (event.key !== "Tab") return;
        const buttons = Array.from(
          event.currentTarget.querySelectorAll<HTMLButtonElement>(
            "button:enabled",
          ),
        );
        if (!buttons.length) return;
        event.preventDefault();
        const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
        buttons[
          (i + (event.shiftKey ? -1 : 1) + buttons.length) % buttons.length
        ]?.focus();
      }}
    >
      <div
        className={s.wheel}
        role="group"
        aria-label="Choose a mana color"
        style={manaWheelPosition(
          rect,
          width || window.innerWidth,
          height || window.innerHeight,
        )}
      >
        {manaSectors(options).map(({ option, clipPath, left, top }, index, list) => {
          const splitHalf = list.length === 2;
          return (
            <button
              type="button"
              key={option.handle}
              disabled={pending}
              aria-label={option.label}
              className={s.color}
              data-symbol={option.symbol}
              style={
                splitHalf
                  ? {
                      clipPath: "none",
                      left: index === 0 ? "0" : "50%",
                      right: index === 0 ? "50%" : "0",
                      width: "50%",
                    }
                  : { clipPath }
              }
              onClick={() => actions.choose(option.handle)}
            >
              <img
                alt=""
                src={`/mana-symbols/${option.symbol}.svg`}
                style={
                  splitHalf
                    ? { left: index === 0 ? "42%" : "58%", top: "50%" }
                    : { left, top }
                }
              />
            </button>
          );
        })}
        {options.length > 1 && (
          <span aria-hidden="true" className={s.hub}>
            {tap && <img alt="" src={tap} />}
          </span>
        )}
      </div>
    </div>
  );
}
