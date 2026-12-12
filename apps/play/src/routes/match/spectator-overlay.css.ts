import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { compactContentTop } from "../../components/shell/frames.css";
import {
  glassEdge,
  navigationGlass,
  TOUCH_TARGET,
} from "../../components/shell/glass.css";

const standardMotion = "(prefers-reduced-motion: no-preference)";

export const overlayRoot = style({
  position: "fixed",
  top: "calc(12px + env(safe-area-inset-top, 0px))",
  left: "50%",
  transform: "translateX(-50%)",
  zIndex: 30,
  // Keep the fixed utilities reachable, including on the narrowest desktop layout.
  width: "min(calc(100vw - 400px), 760px)",
  selectors: {
    ':root[data-shell="compact"] &': {
      top: compactContentTop,
      width: "min(92vw, 760px)",
      maxHeight: `calc(100dvh - ${compactContentTop} - max(12px, env(safe-area-inset-bottom, 0px)))`,
    },
  },
  maxHeight: "calc(100dvh - 24px - env(safe-area-inset-top, 0px))",
  overflowY: "auto",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "10px 14px",
  borderRadius: t.size.radius,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.color.ink,
  fontFamily: t.font.face,
  boxSizing: "border-box",
  pointerEvents: "auto",
  "@media": {
    "(prefers-contrast: more)": {
      borderColor: t.color.gold,
    },
    "(forced-colors: active)": {
      background: "Canvas",
      color: "CanvasText",
      borderColor: "CanvasText",
    },
  },
});

export const headerRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  flexWrap: "wrap",
});

export const eventMeta = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "8px",
  fontSize: t.type.xs,
  lineHeight: 1.3,
  letterSpacing: "0.05em",
  textTransform: "uppercase",
  color: t.ink.secondary,
});

export const delayBadge = style({
  padding: "3px 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.goldEdge}`,
  color: t.color.gold,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});

export const toggleButton = style({
  minHeight: TOUCH_TARGET,
  minWidth: TOUCH_TARGET,
  border: `1px solid ${t.color.goldEdge}`,
  borderRadius: t.size.radius,
  background: "transparent",
  color: t.color.ink,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  padding: "6px 12px",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: "border-color 140ms ease, background-color 140ms ease",
    },
  },
  selectors: {
    "&:hover": {
      borderColor: t.color.gold,
      background: `color-mix(in srgb, ${t.color.gold} 14%, transparent)`,
    },
    "&:active": {
      background: `color-mix(in srgb, ${t.color.gold} 24%, transparent)`,
    },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});

export const seatsGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fit, minmax(min(220px, 100%), 1fr))",
  gap: "10px",
});

export const seatCard = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "8px 10px",
  borderRadius: t.size.radius,
  border: `1px solid color-mix(in srgb, ${t.color.goldEdge} 60%, transparent)`,
  background: t.glass.recessed,
  "@media": {
    "(forced-colors: active)": {
      background: "Canvas",
      borderColor: "CanvasText",
    },
  },
});

export const seatCardActive = style({
  borderColor: t.color.gold,
});

export const seatTopRow = style({
  minWidth: 0,
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "8px",
});

export const seatNameGroup = style({
  minWidth: 0,
  display: "flex",
  alignItems: "center",
  gap: "6px",
});

export const seatName = style({
  fontSize: t.type.md,
  fontWeight: 600,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const activeTurnPill = style({
  flexShrink: 0,
  padding: "1px 6px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.gold}`,
  color: t.color.gold,
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.05em",
  textTransform: "uppercase",
});

export const lifeTotal = style({
  flexShrink: 0,
  fontSize: t.type.display,
  lineHeight: 1,
  fontWeight: 700,
  fontVariantNumeric: "tabular-nums",
  color: t.color.gold,
});

export const statRow = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "10px",
  fontSize: t.type.xs,
  color: t.color.muted,
  fontVariantNumeric: "tabular-nums",
});

export const handList = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "4px",
  margin: 0,
  padding: 0,
  listStyle: "none",
});

export const handChip = style({
  padding: "2px 6px",
  borderRadius: t.radius.sm,
  border: `1px solid color-mix(in srgb, ${t.color.goldEdge} 45%, transparent)`,
  fontSize: t.type.xs,
  color: t.color.ink,
});
