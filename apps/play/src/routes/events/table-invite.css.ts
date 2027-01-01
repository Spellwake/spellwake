import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

// With room for it, the link and the search stay in view while friends scroll.
const roomy = "(min-width: 641px) and (min-height: 561px)";

export const body = style({
  "@media": { [roomy]: { overflow: "hidden" } },
});
export const label = style({
  display: "block",
  margin: "0 0 8px",
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.secondary,
});
export const friends = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: "12px",
    paddingTop: "20px",
  },
]);
globalStyle(`${body} > ${friends}`, {
  "@media": { [roomy]: { flex: "1 1 0", minHeight: 0 } },
});
export const friendsTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
});
export const list = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  "@media": {
    [roomy]: {
      flex: "1 1 auto",
      minHeight: 0,
      overflowY: "auto",
      overscrollBehavior: "contain",
      scrollbarWidth: "thin",
      scrollbarColor: `${t.chrome.scrollbar} transparent`,
    },
  },
});
export const emptyWell = style({
  display: "grid",
  placeItems: "center",
  padding: "8px 12px 12px",
});
export const friend = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  width: "100%",
  padding: "10px 12px",
  flexShrink: 0,
  border: `1px solid ${stage.paneDivider}`,
  borderRadius: t.radius.lg,
  background: t.glass.recessed,
  color: t.ink.ivory,
  selectors: {
    "&:hover": {
      borderColor: t.glass.border,
      background: t.chrome.hover,
    },
  },
  "@media": {
    [standardMotion]: {
      transition: "background-color 140ms ease, border-color 140ms ease",
    },
  },
});
export const friendIdentity = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  flex: 1,
});
export const portraitPlaceholder = style({
  display: "inline-block",
  borderRadius: "50%",
  flexShrink: 0,
  border: "1px solid rgba(255, 255, 255, 0.1)",
  background: "rgba(255, 255, 255, 0.05)",
});
export const name = style({
  overflow: "hidden",
  whiteSpace: "nowrap",
  textOverflow: "ellipsis",
  font: `500 ${t.type.lg}/1.25 ${shellTokens.serif}`,
  color: t.ink.ivory,
});
export const statusTag = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "6px 10px",
  borderRadius: t.radius.pill,
  border: "1px solid rgba(255, 255, 255, 0.09)",
  background: "rgba(255, 255, 255, 0.03)",
  fontSize: t.type.sm,
  fontWeight: 500,
  color: t.ink.muted,
  flexShrink: 0,
  selectors: {
    '&[data-invited="true"]': {
      borderColor: "rgba(215, 183, 124, 0.28)",
      background: "rgba(215, 183, 124, 0.08)",
      color: t.ink.gold,
    },
  },
});
export const muted = style({
  fontSize: t.type.sm,
  color: t.ink.muted,
  flexShrink: 0,
});
