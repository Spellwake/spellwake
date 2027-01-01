import { useEffect, useId, useRef, type ReactElement } from "react";
import { manaSymbolUrl } from "@spellwake/card-renderer/mana-symbols";
import type { PlayerDecision } from "@spellwake/application-contracts";
import { manaSymbols } from "../../match/seat-counters";
import { manaSectors, manaWheelPosition } from "../../match/mana-wheel";
import { useAnchors } from "./anchors";
import * as s from "./permanent-actions.css";

type Choice = { handle: string; label: string; symbol: string };

const SLICE_FILLS: Record<string, [string, string]> = {
  W: ["#f6eed2", "#dfd0a0"],
  U: ["#c2e8fb", "#7caed6"],
  B: ["#aba0ad", "#776b7c"],
  R: ["#f8bda0", "#cf7b61"],
  G: ["#98d0ae", "#5d9c78"],
  C: ["#c8c9c7", "#95979a"],
};

/**
 * Match ONLY mana-ability color choices so spells and permanent ETB color
 * prompts (e.g. Hall of Triumph) stay on the Obsidian Glass card decision
 * workspace instead of hijacking the floating permanent tap wheel.
 */
export function colorChoices(
  decision: PlayerDecision | undefined,
  manaSource?: { handle: string; name?: string | null } | null,
): Choice[] | null {
  if (decision?.kind !== "mana-color" || decision.domain.kind !== "options")
    return null;
  const label = decision.subjectLabel?.trim() ?? "";
  const isSyntheticManaLabel = !label || /^mana ability$/i.test(label);
  const matchesTappedSource =
    Boolean(manaSource?.handle) &&
    (!decision.castingSource || decision.castingSource === manaSource!.handle) &&
    (isSyntheticManaLabel ||
      (Boolean(manaSource?.name) && manaSource!.name === label));
  if (!isSyntheticManaLabel && !matchesTappedSource) return null;
  const result: Choice[] = [];
  for (const { label: optionLabel, handle } of decision.domain.options) {
    const mana = Object.values(manaSymbols).find(
      (item) => item.label.toLowerCase() === optionLabel.toLowerCase() + " mana",
    );
    if (!mana) return null;
    result.push({ label: optionLabel, handle, symbol: mana.symbol });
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

/** Fast 1-click radial SVG mana wheel anchored directly above the tapped permanent. */
export function PermanentActions({
  source,
  origin,
  actions,
  pending,
  follow,
}: PermanentActionsProps): ReactElement {
  const { options } = actions;
  const root = useRef<HTMLDivElement>(null);
  const gradPrefix = useId().replace(/:/g, "");
  const name = "card:" + source;
  const { rects, width, height } = useAnchors(
    root,
    source ? [name] : [],
    follow,
  );
  const rect = rects.get(name) ?? origin;
  const sectors = manaSectors(options);
  const iconSize = sectors.length <= 2 ? 46 : sectors.length === 3 ? 44 : 40;

  useEffect(() => {
    const el = root.current;
    const previous = document.activeElement;
    el?.querySelector<SVGGElement>('[role="button"]')?.focus({ preventScroll: true });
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
          event.currentTarget.querySelectorAll<HTMLElement>(
            '[role="button"]:not([aria-disabled="true"])',
          ),
        );
        if (!buttons.length) return;
        event.preventDefault();
        const i = buttons.indexOf(document.activeElement as HTMLElement);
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
        <svg viewBox="0 0 200 200" className={s.svg}>
          <defs>
            {Object.entries(SLICE_FILLS).map(([sym, [topColor, botColor]]) => (
              <linearGradient
                key={sym}
                id={`${gradPrefix}-${sym}`}
                x1="0%"
                y1="0%"
                x2="100%"
                y2="100%"
              >
                <stop offset="0%" stopColor={topColor} />
                <stop offset="100%" stopColor={botColor} />
              </linearGradient>
            ))}
          </defs>

          <circle cx="100" cy="100" r="95" className={s.outerRim} />

          {sectors.map(({ option, path, iconX, iconY }) => (
            <g
              key={option.handle}
              role="button"
              tabIndex={pending ? -1 : 0}
              aria-label={option.label}
              aria-disabled={pending ? "true" : undefined}
              className={s.slice}
              data-symbol={option.symbol}
              onClick={() => {
                if (!pending) actions.choose(option.handle);
              }}
              onKeyDown={(event) => {
                if (pending) return;
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  actions.choose(option.handle);
                }
              }}
            >
              <path
                d={path}
                fill={`url(#${gradPrefix}-${option.symbol})`}
                className={s.slicePath}
              />
              <image
                href={`/mana-symbols/${option.symbol}.svg`}
                x={iconX - iconSize / 2}
                y={iconY - iconSize / 2}
                width={iconSize}
                height={iconSize}
              />
            </g>
          ))}

          <circle cx="100" cy="100" r="94" className={s.rim} />

          {options.length > 1 && (
            <>
              <circle cx="100" cy="100" r="30" className={s.hubCircle} />
              {tap && (
                <image
                  href={tap}
                  x="81"
                  y="81"
                  width="38"
                  height="38"
                  className={s.hubIcon}
                />
              )}
            </>
          )}
        </svg>
      </div>
    </div>
  );
}
