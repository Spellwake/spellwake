import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const stage = style({
  display: "grid",
  justifyItems: "center",
  perspective: 1100,
  gap: 14,
  padding: "8px 0",
});

export const card = style({
  position: "relative",
  width: "min(100%, 334px, 42dvh)",
  aspectRatio: "1062 / 1482",
  transformStyle: "preserve-3d",
  selectors: {
    '&[data-revealed="true"]': { transform: "rotateY(180deg)" },
  },
  "@media": {
    "(prefers-reduced-motion: no-preference)": {
      selectors: { '&[data-fast="false"]': { transition: "transform 280ms ease-out" } },
    },
    "(max-height: 510px)": { width: "min(100%, 268px)" },
  },
});

const face = style({
  position: "absolute",
  inset: 0,
  borderRadius: "4.6%",
  boxShadow: t.shadow.card,
  backfaceVisibility: "hidden",
});

export const back = style([face, {
  cursor: "pointer",
  padding: 0,
  border: 0,
  background: "transparent",
  ":focus-visible": { outline: `2px solid ${t.ink.gold}` },
}]);
export const backImage = style({ display: "block", width: "100%", borderRadius: "4.6%" });
export const front = style([face, { transform: "rotateY(180deg)" }]);
export const scope = style({ fontSize: t.type.sm, color: t.ink.secondary });
