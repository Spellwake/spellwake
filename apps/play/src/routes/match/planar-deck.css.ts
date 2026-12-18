import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";

export const panel = style({
  ...navigationGlass,
  containerType: "inline-size",
  display: "flex",
  gap: 4,
  alignItems: "center",
  alignSelf: "flex-end",
  width: "min(100%, 328px)",
  padding: 6,
  borderRadius: t.radius.lg,
  border: `1px solid ${glassEdge}`,
  boxShadow: t.shadow.card,
  pointerEvents: "auto",
});
export const plane = style({
  display: "grid",
  gridTemplateColumns: "auto minmax(0, 1fr)",
  selectors: {
    '&[data-scan=true]': { gridTemplateColumns: "minmax(0, 78px) auto minmax(0, 1fr)" },
  },
  "@container": {
    "(max-width: 278px)": {
      selectors: { '&[data-scan=true]': { gridTemplateColumns: "minmax(0, 86px) auto" } },
    },
  },
  alignItems: "center",
  alignContent: "center",
  columnGap: 4,
  flex: 1,
  minWidth: 0,
  textAlign: "left",
  cursor: "pointer",
  padding: "3px 2px",
  border: 0,
  background: "transparent",
  color: t.ink.ivory,
  borderRadius: t.radius.sm,
  ":hover": { background: t.chrome.hover },
  ":focus-visible": { outline: `2px solid ${t.color.focus}` },
});
export const label = style({
  minWidth: 0,
  display: "grid",
  "@container": {
    "(max-width: 278px)": {
      selectors: { [`${plane}[data-scan=true] &`]: { display: "none" } },
    },
  },
});
export const thumbnail = style({ display: "block", gridRow: "1 / 3" });
export const inspector = style({
  selectors: {
    "&&": { width: "min(828px, max(560px, 79dvh))" },
  },
});
export const scan = style({
  display: "block",
  aspectRatio: "680 / 488",
  width: "100%",
  position: "relative",
  overflow: "hidden",
  borderRadius: "3.3% / 4.6%",
  boxShadow: t.shadow.card,
});
export const image = style({
  position: "absolute",
  height: "139.3443%",
  width: "71.7647%",
  left: "50%",
  top: "50%",
  transform: "translate(-50%, -50%) rotate(90deg)",
});
export const name = style({
  alignSelf: "end",
  display: "-webkit-box",
  WebkitBoxOrient: "vertical",
  WebkitLineClamp: 2,
  overflow: "hidden",
  overflowWrap: "anywhere",
  font: `600 ${t.type.sm}/1.3 ${t.font.face}`,
});
export const status = style({
  overflowWrap: "anywhere",
  color: t.ink.gold,
  font: `500 ${t.type.xs}/1.4 ${t.font.face}`,
});
export const details = style({
  display: "grid",
  gap: 8,
  whiteSpace: "pre-line",
  color: t.ink.primary,
  fontSize: t.type.md,
  lineHeight: 1.5,
  marginBottom: 12,
});
export const footer = style({
  display: "grid",
  gridTemplateColumns: "minmax(110px, 2fr) 3fr",
  gap: 18,
  alignItems: "center",
});
export const hint = style({
  display: "grid",
  gap: 8,
  fontSize: t.type.sm,
  lineHeight: 1.4,
  color: t.ink.secondary,
});
