import { style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";

const STACKED = "settings (inline-size < 46rem)";
const sans = '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif';
const muted = "rgba(232, 222, 200, 0.68)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/** Shared tabbed dialog layout used by Policy & Commitment and SectionTabs. */
export const layout = style({
  containerName: "settings",
  containerType: "inline-size",
  position: "relative",
  minHeight: "440px",
  display: "flex",
});

export const columns = style({
  flex: 1,
  minWidth: 0,
  display: "grid",
  gridTemplateColumns: "196px 1px minmax(0, 1fr)",
  "@container": {
    [STACKED]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateRows: "auto 1px minmax(0, 1fr)",
    },
  },
});

export const divider = style({
  background: dividerTokens.cutY,
  "@container": {
    [STACKED]: {
      background: dividerTokens.cutX,
    },
  },
});

export const sections = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  padding: "4px 14px 4px 0",
  "@container": {
    [STACKED]: {
      flexDirection: "row",
      flexWrap: "wrap",
      gap: "6px",
      padding: "0 0 12px",
    },
  },
});

export const section = style({
  appearance: "none",
  position: "relative",
  flex: "none",
  minHeight: "40px",
  padding: "0 14px",
  border: "1px solid transparent",
  borderRadius: "8px",
  background: "transparent",
  color: muted,
  font: `500 14px/1.2 ${sans}`,
  textAlign: "start",
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: {
    "&:hover:not([aria-disabled=true])": {
      background: "rgba(255, 255, 255, 0.04)",
      color: shellTokens.ink,
    },
    "&:focus-visible": focus,
    '&[aria-selected="true"]': { color: shellTokens.active },
    '&[aria-disabled="true"]': { opacity: 0.4, cursor: "default" },
  },
  "@media": { [touch]: { minHeight: `max(40px, ${TOUCH_TARGET})` } },
  "@container": { [STACKED]: { minHeight: "36px", padding: "0 12px" } },
});

/** The filled plate that travels to the selected section. */
export const sectionPlate = style({
  position: "absolute",
  inset: -1,
  zIndex: 0,
  border: "1px solid rgba(212, 182, 121, 0.42)",
  borderRadius: "8px",
  background:
    "linear-gradient(105deg, rgba(212, 182, 121, 0.14), rgba(212, 182, 121, 0.05))",
  boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.08)",
});

export const sectionLabel = style({ position: "relative", zIndex: 1 });

export const panel = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  padding: "4px 4px 0 28px",
  "@container": { [STACKED]: { padding: "18px 0 0" } },
});

export const heading = style({
  margin: 0,
  font: `500 22px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  letterSpacing: "0.01em",
});
