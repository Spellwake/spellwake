import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTop,
} from "@spellwake/ui/tokens";
import { focus, phone, surface } from "./crucible.css";
export const api = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr)",
  gap: t.space.lg,
});
export const request = style({
  ...surface,
  display: "grid",
  alignItems: "center",
  gridTemplateColumns: "auto minmax(0,1fr) auto auto",
  padding: t.space.sm,
  paddingLeft: t.space.lg,
  gap: t.space.md,
  "@media": {
    [phone]: { gap: t.space.sm, padding: t.space.md },
    "screen and (max-width: 520px)": {
      gridTemplateColumns: "auto minmax(0,1fr) auto",
    },
  },
});
globalStyle(`${request} button:last-child`, {
  background: `linear-gradient(${t.ink.goldBright}, ${t.ink.gold})`,
  color: t.ink.inverse,
  borderRadius: t.radius.sm,
  "@media": { "screen and (max-width: 520px)": { gridColumn: "1 / -1" } },
});
globalStyle(`${request} button:last-child:disabled`, {
  opacity: 1,
  background: t.status.warningFill,
  color: t.ink.goldBright,
});
globalStyle(`${request} strong`, {
  background: t.status.liveInk,
  color: t.ink.inverse,
  padding: `${t.space.xs} ${t.space.sm}`,
  borderRadius: t.radius.sm,
  fontSize: t.type.md,
  lineHeight: 1.15,
});
globalStyle(`${request} code`, {
  fontFamily: t.font.mono,
  color: t.ink.primary,
  fontSize: t.type.lg,
  "@media": { [phone]: { fontSize: t.type.md } },
});
export const examples = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 2fr) minmax(0, 3fr)",
  gap: t.space.md,
  "@media": {
    "screen and (min-width:941px) and (max-width:1210px), screen and (max-width:660px)":
      { gridTemplateColumns: "minmax(0,1fr)" },
  },
});
export const codePanel = style({
  ...surface,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  background: t.glass.control,
});
export const codeHeading = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    gap: t.space.xs,
    padding: `${t.space.sm} ${t.space.sm} ${t.space.sm} ${t.space.lg}`,
  },
]);
globalStyle(`${codeHeading} h3`, {
  fontSize: t.type.lg,
  color: t.ink.goldBright,
  fontWeight: 600,
});
globalStyle(`${codeHeading} button:first-of-type`, { marginLeft: "auto" });
export const status = style({
  color: t.status.warningInk,
  fontSize: t.type.sm,
  fontWeight: 500,
  marginLeft: t.space.sm,
  paddingInline: t.space.sm,
  borderRadius: t.radius.sm,
  selectors: {
    '&[data-ok="true"]': {
      color: t.status.liveInk,
      background: t.status.liveFill,
    },
  },
});
const codeButton = {
  border: 0,
  background: "transparent",
  cursor: "pointer",
  color: t.ink.secondary,
} as const;
export const tool = style({
  ...codeButton,
  display: "grid",
  placeItems: "center",
  padding: t.space.sm,
  borderRadius: t.radius.sm,
  selectors: {
    '&[aria-expanded="true"]': {
      color: t.ink.gold,
      background: t.glass.control,
    },
  },
});
export const languages = style({
  display: "flex",
  gap: t.space.md,
  marginInline: t.space.lg,
});
globalStyle(`${languages} button`, {
  ...codeButton,
  padding: `${t.space.sm} 0`,
  fontSize: t.type.md,
});
globalStyle(`${languages} button:hover, ${tool}:hover`, {
  color: t.ink.primary,
  background: t.glass.control,
});
globalStyle(`${languages} [aria-pressed=true]`, {
  borderBottom: `1px solid ${t.ink.gold}`,
  color: t.ink.ivory,
});
export const metadata = style([
  dividerTop,
  {
    padding: t.space.lg,
    fontSize: t.type.md,
  },
]);
globalStyle(`${metadata} dd`, { color: t.ink.primary });
globalStyle(`${metadata} dd + dt`, { marginTop: t.space.md });
export const filters = style([
  dividerBottom,
  {
    display: "grid",
    gap: t.space.sm,
    padding: t.space.md,
  },
]);
export const notice = style({
  padding: `${t.space.sm} ${t.space.lg} 0`,
  fontSize: t.type.md,
});
export const output = style({
  flex: 1,
  margin: 0,
  padding: t.space.lg,
  maxHeight: "min(342px,34dvh)",
  minHeight: "96px",
  overflow: "auto",
  font: `400 ${t.type.md}/1.65 ${t.font.mono}`,
  color: t.ink.primary,
  whiteSpace: "pre-wrap",
  overflowWrap: "anywhere",
  ":focus-visible": { ...focus, outlineOffset: "-4px" },
});
globalStyle(`${output} code`, { font: "inherit" });
export const property = style({ color: t.status.infoInk });
export const literal = style({ color: t.status.dangerInk });
