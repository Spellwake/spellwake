// TODO(legacy-ui): Legacy UI styles — rework onto shared obsidian-glass tokens (no hard-coded chrome).
import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { TOUCH_TARGET } from "../../components/shell/glass.css";

const standardMotion = "(prefers-reduced-motion: no-preference)";

export const overlayRoot = style({
  position: "fixed",
  top: "calc(12px + env(safe-area-inset-top, 0px))",
  left: "50%",
  transform: "translateX(-50%)",
  zIndex: 30,
  width: "min(92vw, 760px)",
  maxHeight: "calc(100dvh - 24px - env(safe-area-inset-top, 0px))",
  overflowY: "auto",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "10px 14px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.goldEdge}`,
  background: `color-mix(in srgb, ${t.color.menu} 92%, transparent)`,
  color: t.color.ink,
  fontFamily: t.font.face,
  boxSizing: "border-box",
  pointerEvents: "auto",
  "@media": {
    "(prefers-reduced-transparency: reduce)": {
      background: t.color.menu,
    },
    "(prefers-contrast: more)": {
      background: t.color.menu,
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
  fontSize: "13px",
  lineHeight: 1.3,
  letterSpacing: "0.05em",
  textTransform: "uppercase",
  color: t.color.muted,
});

export const delayBadge = style({
  padding: "3px 8px",
  borderRadius: "999px",
  border: `1px solid ${t.color.goldEdge}`,
  color: t.color.gold,
  fontSize: "12px",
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
  fontSize: "13px",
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
  background: `color-mix(in srgb, ${t.color.menu} 70%, transparent)`,
  "@media": {
    "(prefers-reduced-transparency: reduce)": {
      background: t.color.menu,
    },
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
  fontSize: "16px",
  fontWeight: 600,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const activeTurnPill = style({
  flexShrink: 0,
  padding: "1px 6px",
  borderRadius: "999px",
  border: `1px solid ${t.color.gold}`,
  color: t.color.gold,
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.05em",
  textTransform: "uppercase",
});

export const lifeTotal = style({
  flexShrink: 0,
  fontSize: "26px",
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
  fontSize: "13px",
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
  borderRadius: "4px",
  border: `1px solid color-mix(in srgb, ${t.color.goldEdge} 45%, transparent)`,
  fontSize: "12px",
  color: t.color.ink,
});
