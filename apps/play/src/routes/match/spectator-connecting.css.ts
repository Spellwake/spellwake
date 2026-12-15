import { keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

const logoAuraPulse = keyframes({
  "0%, 100%": {
    /* token-allow: subtle warm lantern gold emblem halo at rest */
    filter: "drop-shadow(0 0 22px rgba(212, 166, 87, 0.34))",
  },
  "50%": {
    /* token-allow: gentle breathing warm lantern gold emblem halo */
    filter: "drop-shadow(0 0 34px rgba(231, 197, 124, 0.54))",
  },
});

export const overlay = style({
  position: "fixed",
  inset: 0,
  zIndex: 120,
  display: "grid",
  placeItems: "center",
  padding: "32px 24px",
  overflowY: "auto",
  /* token-allow: full-bleed opaque obsidian loading canvas with warm top glow */
  backgroundColor: "#080a0f",
  /* token-allow: subtle warm lantern ambient radial sheen over obsidian base */
  backgroundImage:
    "radial-gradient(ellipse 68% 46% at 50% 16%, rgba(212, 166, 87, 0.11) 0%, rgba(20, 25, 36, 0.56) 48%, transparent 100%)",
  color: t.ink.ivory,
  opacity: 1,
  "@media": {
    [standardMotion]: {
      transition: "opacity 320ms cubic-bezier(0.22, 1, 0.36, 1)",
    },
  },
  selectors: {
    '&[data-ready="true"]': {
      opacity: 0,
      pointerEvents: "none",
    },
  },
});

export const firefliesCanvas = style({
  position: "fixed",
  inset: 0,
  width: "100%",
  height: "100%",
  pointerEvents: "none",
  zIndex: 0,
});

export const inner = style({
  position: "relative",
  zIndex: 1,
  width: "min(880px, 100%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "32px",
  "@media": {
    "(max-width: 680px)": {
      gap: "24px",
    },
  },
});

export const header = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  textAlign: "center",
  gap: "10px",
});

export const logoWrap = style({
  display: "grid",
  placeItems: "center",
  marginBottom: "4px",
  /* token-allow: warm gold emblem aura */
  filter: "drop-shadow(0 0 24px rgba(212, 166, 87, 0.38))",
  "@media": {
    [standardMotion]: {
      animation: `${logoAuraPulse} 2.8s ease-in-out infinite`,
    },
  },
});

export const logo = style({
  width: "108px",
  height: "108px",
  objectFit: "contain",
  "@media": {
    "(max-width: 680px)": {
      width: "88px",
      height: "88px",
    },
  },
});

export const subtitle = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  letterSpacing: "0.02em",
  color: t.ink.muted,
});
