import { keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

const cardEnter = keyframes({
  from: {
    opacity: 0,
    transform: "translateY(10px) scale(0.985)",
  },
  to: {
    opacity: 1,
    transform: "translateY(0) scale(1)",
  },
});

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

const barSheen = keyframes({
  "0%": { transform: "translateX(-120%)" },
  "100%": { transform: "translateX(260%)" },
});

const indeterminateSlide = keyframes({
  "0%": { transform: "translateX(-110%)" },
  "100%": { transform: "translateX(270%)" },
});

/**
 * Full-screen midnight obsidian loading overlay matching Concept A:
 * centered Spellwake morph emblem + serif title lockup above a responsive grid
 * of smoked-obsidian glass seat cards with 3D metallic portrait seals and
 * animated brushed-gold load bars.
 */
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

export const inner = style({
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

export const title = style({
  margin: 0,
  font: `600 ${t.type.hero}/1.12 ${t.font.display}`,
  letterSpacing: "0.015em",
  color: t.ink.ivory,
});

export const subtitle = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  letterSpacing: "0.02em",
  color: t.ink.muted,
});

export const grid = style({
  width: "100%",
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "16px",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12px",
    },
  },
});

export const seatCard = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: "20px 22px 18px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.card,
  overflow: "hidden",
  "@media": {
    [standardMotion]: {
      animation: `${cardEnter} 360ms cubic-bezier(0.22, 1, 0.36, 1) both`,
      transition: "border-color 240ms ease, box-shadow 240ms ease",
    },
  },
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: "0 0 auto 0",
      height: "52px",
      /* token-allow: subtle warm ambient top sheen on obsidian seat card */
      background:
        "radial-gradient(ellipse 70% 100% at 50% 0%, rgba(212, 166, 87, 0.1) 0%, transparent 100%)",
      pointerEvents: "none",
    },
    '&[data-viewer="true"]': {
      borderColor: t.chrome.selectedBorder,
    },
    '&[data-seat-ready="true"]': {
      /* token-allow: subtle sage-tinted completion hairline when a seat is ready */
      borderColor: "rgba(126, 206, 152, 0.34)",
    },
  },
});

export const seatTop = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "16px",
  minWidth: 0,
});

export const avatarWrap = style({
  width: "76px",
  height: "76px",
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  /* token-allow: portrait seal elevation shadow */
  filter: "drop-shadow(0 8px 16px rgba(0, 0, 0, 0.58))",
});

export const identity = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
  flex: 1,
});

export const seatName = style({
  margin: 0,
  font: `600 ${t.type.lg}/1.2 ${t.font.display}`,
  letterSpacing: "0.01em",
  color: t.ink.ivory,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: {
    [`${seatCard}[data-viewer="true"] &`]: {
      color: t.ink.goldBright,
    },
  },
});

export const commanderLine = style({
  margin: 0,
  font: `400 ${t.type.xs}/1.3 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const progressRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "12px",
});

export const barTrack = style({
  position: "relative",
  flex: 1,
  height: "6px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.recessed,
  border: `1px solid ${t.glass.divider}`,
  overflow: "hidden",
});

export const barFill = style({
  position: "relative",
  display: "block",
  height: "100%",
  borderRadius: t.radius.pill,
  overflow: "hidden",
  /* token-allow: brushed warm gold loading fill gradient */
  background: "linear-gradient(90deg, #b89048 0%, #e7c57c 100%)",
  /* token-allow: subtle warm gold glow along active progress bar */
  boxShadow: "0 0 10px rgba(212, 166, 87, 0.42)",
  "@media": {
    [standardMotion]: {
      transition:
        "width 240ms cubic-bezier(0.22, 1, 0.36, 1), background 280ms ease, box-shadow 280ms ease",
    },
  },
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      inset: 0,
      width: "42%",
      /* token-allow: traveling specular sheen across active gold progress bar */
      background:
        "linear-gradient(90deg, transparent 0%, rgba(255, 248, 226, 0.65) 50%, transparent 100%)",
      opacity: 0.9,
      pointerEvents: "none",
    },
    [`${seatCard}[data-seat-ready="true"] &`]: {
      /* token-allow: calm sage-emerald completion gradient when seat reaches 100% */
      background: "linear-gradient(90deg, #4b8f64 0%, #7ece98 100%)",
      /* token-allow: soft sage completion glow */
      boxShadow: "0 0 10px rgba(126, 206, 152, 0.35)",
    },
    [`${seatCard}[data-seat-ready="true"] &::after`]: {
      opacity: 0,
    },
  },
});

export const barFillAnimated = style({
  selectors: {
    "&::after": {
      "@media": {
        [standardMotion]: {
          animation: `${barSheen} 1.35s ease-in-out infinite`,
        },
      },
    },
    [`${seatCard}[data-seat-ready="true"] &::after`]: {
      animation: "none",
    },
  },
});

export const barIndeterminate = style({
  display: "block",
  width: "40%",
  height: "100%",
  borderRadius: t.radius.pill,
  /* token-allow: subtle warm gold connecting sweep */
  background:
    "linear-gradient(90deg, transparent 0%, rgba(231, 197, 124, 0.85) 50%, transparent 100%)",
  "@media": {
    [standardMotion]: {
      animation: `${indeterminateSlide} 1.35s ease-in-out infinite`,
    },
  },
});

export const statusLabel = style({
  flexShrink: 0,
  minWidth: "46px",
  textAlign: "right",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.gold,
  selectors: {
    [`${seatCard}[data-seat-ready="true"] &`]: {
      color: t.status.successInk,
    },
    [`${seatCard}[data-connecting="true"] &`]: {
      color: t.ink.muted,
    },
  },
});
