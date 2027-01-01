import { globalStyle, style } from "@vanilla-extract/css";
import { settleTransition, standardMotion } from "@spellwake/ui/motion";
import {
  controlTokens as t,
  dividerBottom,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { shell } from "../../components/stage-dialog.css";

const phone = "screen and (max-width: 660px)";

const panelSurface = {
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
} as const;

export const api = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  gap: t.space.md,
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.5 ${t.font.face}`,
});

export const intro = style({
  margin: 0,
  color: t.ink.secondary,
  fontSize: t.type.sm,
});

export const request = style({
  ...panelSurface,
  display: "grid",
  alignItems: "center",
  gridTemplateColumns: "auto minmax(0, 1fr) auto auto",
  padding: t.space.xs,
  paddingLeft: t.space.md,
  gap: t.space.sm,
  "@media": {
    [phone]: {
      gridTemplateColumns: "auto minmax(0, 1fr) auto",
      padding: t.space.sm,
    },
  },
});

export const method = style({
  background: t.status.liveInk,
  color: t.ink.inverse,
  padding: `${t.space.xs} ${t.space.sm}`,
  borderRadius: t.radius.sm,
  fontSize: t.type.xs,
  fontWeight: 700,
  letterSpacing: "0.04em",
  lineHeight: 1.15,
});

export const endpointPath = style({
  fontFamily: t.font.mono,
  color: t.ink.primary,
  fontSize: t.type.sm,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  minWidth: 0,
});

export const tryButton = style({
  "@media": {
    [phone]: { gridColumn: "1 / -1", width: "100%" },
  },
});

export const examples = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 44fr) minmax(0, 56fr)",
  gap: t.space.md,
  "@media": {
    "screen and (max-width: 780px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const codePanel = style({
  ...panelSurface,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  minHeight: "20rem",
  maxHeight: "24rem",
});

export const codeHeading = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    gap: t.space.xs,
    padding: `${t.space.xs} ${t.space.sm} ${t.space.xs} ${t.space.md}`,
  },
]);

globalStyle(`${codeHeading} h3`, {
  margin: 0,
  fontSize: t.type.sm,
  fontWeight: 600,
  color: t.ink.goldBright,
});

globalStyle(`${codeHeading} button:first-of-type`, {
  marginLeft: "auto",
});

export const status = style({
  color: t.status.warningInk,
  fontSize: t.type.xs,
  fontWeight: 500,
  marginLeft: t.space.xs,
  padding: `2px ${t.space.sm}`,
  borderRadius: t.radius.sm,
  selectors: {
    '&[data-ok="true"]': {
      color: t.status.liveInk,
      background: t.status.liveFill,
    },
  },
});

export const tool = style({
  border: 0,
  background: "transparent",
  cursor: "pointer",
  color: t.ink.secondary,
  display: "grid",
  placeItems: "center",
  padding: t.space.xs,
  borderRadius: t.radius.sm,
  "@media": {
    [standardMotion]: {
      transition: `color ${settleTransition}, background-color ${settleTransition}`,
    },
  },
  ":hover": { color: t.ink.primary, background: t.color.surface },
  ":focus-visible": {
    outline: `2px solid ${t.color.focus}`,
    outlineOffset: "2px",
  },
});

export const languages = style([
  dividerBottom,
  {
    display: "flex",
    gap: t.space.xs,
    paddingInline: t.space.sm,
  },
]);

globalStyle(`${languages} button`, {
  border: 0,
  borderBottom: "2px solid transparent",
  background: "transparent",
  cursor: "pointer",
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  padding: `${t.space.sm} ${t.space.sm}`,
});

globalStyle(`${languages} button[aria-pressed="true"]`, {
  color: t.ink.goldBright,
  borderBottomColor: t.ink.gold,
});

globalStyle(`${languages} button:hover`, {
  color: t.ink.primary,
});

globalStyle(`${languages} button:focus-visible`, {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "-2px",
});

export const output = style({
  margin: 0,
  padding: t.space.md,
  flex: 1,
  minHeight: 0,
  overflow: "auto",
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  lineHeight: 1.55,
  color: t.ink.primary,
  whiteSpace: "pre-wrap",
  overflowWrap: "anywhere",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.color.edge} transparent`,
});

export const property = style({ color: t.ink.goldBright });
export const literal = style({ color: t.status.liveInk });

export const metadata = style([
  dividerTop,
  {
    margin: 0,
    display: "grid",
    gridTemplateColumns: "auto minmax(0, 1fr)",
    gap: `${t.space.xs} ${t.space.md}`,
    padding: `${t.space.sm} ${t.space.md}`,
    fontSize: t.type.xs,
  },
]);

globalStyle(`${metadata} dt`, { color: t.ink.muted });
globalStyle(`${metadata} dd`, {
  margin: 0,
  color: t.ink.primary,
  fontFamily: t.font.mono,
});

/** The reference opened over a saved format. The public page keeps its own ground. */
export const dialog = style([
  shell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(1080px, 94vw)" },
    },
  },
]);
globalStyle(`${dialog} > [data-dialog-body]`, { paddingInline: "22px" });
globalStyle(`${dialog} ${request}, ${dialog} ${codePanel}`, {
  background: stage.showcaseBg,
  borderColor: t.glass.divider,
});
globalStyle(`${dialog} ${codePanel}`, {
  // Both panes grow with the window instead of leaving the dialog half empty.
  height: "clamp(260PX, 52dvh, 480px)",
  minHeight: 0,
  maxHeight: "none",
});
