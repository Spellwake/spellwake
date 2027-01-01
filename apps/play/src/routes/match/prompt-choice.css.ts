import { keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTop } from "@spellwake/ui/tokens";

const spin = keyframes({
  from: { transform: "rotate(0deg)" },
  to: { transform: "rotate(360deg)" },
});

const goldTint = `color-mix(in srgb, ${t.ink.gold} 16%, ${t.glass.elevated})`;

export const searchPrompt = style({
  width: "100%",
  display: "flex",
  flexDirection: "column",
  gap: "12PX",
});

export const categoryBadge = style({
  display: "inline-flex",
  alignItems: "center",
  alignSelf: "center",
  padding: `3px ${t.space.sm}`,
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.secondary,
  fontSize: t.type.sm,
  lineHeight: 1.2,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-category="tabletop-honor-system"]': {
      borderColor: t.ink.gold,
      color: t.ink.goldBright,
      background: t.glass.elevated,
    },
  },
});

export const promptCopy = style({
  margin: 0,
  fontSize: t.type.lg,
  color: t.ink.ivory,
  lineHeight: 1.45,
  textAlign: "center",
});

export const promptHint = style({
  margin: 0,
  fontSize: t.type.sm,
  color: t.ink.muted,
  textAlign: "center",
  paddingBlock: "6PX",
});

export const searchLoading = style({
  display: "grid",
  placeItems: "center",
  paddingBlock: "14PX",
  color: t.ink.gold,
});

export const searchSpinner = style({
  animation: `${spin} 850ms linear infinite`,
});

export const results = style({
  display: "flex",
  flexDirection: "column",
  gap: "6PX",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  maxHeight: "34dvh",
  padding: "6PX",
});

export const cardResultRow = style({
  appearance: "none",
  width: "100%",
  boxSizing: "border-box",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12PX",
  padding: "10PX 14PX",
  minHeight: "48PX",
  borderRadius: t.radius.lg,
  border: `1PX solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.ivory,
  textAlign: "left",
  cursor: "pointer",
  transition: "border-color 140ms ease, background 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:enabled:hover": {
      background: t.chrome.hover,
      borderColor: `color-mix(in srgb, ${t.ink.gold} 60%, transparent)`,
    },
    '&[data-picked="true"]': {
      background: goldTint,
      borderColor: t.ink.goldBright,
      boxShadow: `inset 0 0 0 1PX color-mix(in srgb, ${t.ink.goldBright} 40%, transparent)`,
    },
    "&:focus-visible": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "2PX",
    },
    "&:disabled": {
      opacity: 0.5,
      cursor: "default",
    },
  },
});

export const cardResultText = style({
  display: "flex",
  flexDirection: "column",
  gap: "2PX",
  minWidth: 0,
  flex: 1,
});

export const cardResultName = style({
  font: `600 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.ivory,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const cardResultType = style({
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const cardResultMeta = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8PX",
  flexShrink: 0,
});

export const cardResultPips = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "3PX",
});

export const cardResultPip = style({
  width: "14PX",
  height: "14PX",
  borderRadius: "50%",
});

export const cardResultCheck = style({
  color: t.ink.goldBright,
  flexShrink: 0,
});

export const unverifiedOption = style({
  appearance: "none",
  width: "100%",
  boxSizing: "border-box",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10PX",
  padding: "9PX 14PX",
  borderRadius: t.radius.lg,
  border: `1PX dashed ${t.glass.border}`,
  background: "transparent",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  cursor: "pointer",
  transition: "border-color 140ms ease, background 140ms ease, color 140ms ease",
  selectors: {
    "&:enabled:hover": {
      borderColor: t.ink.gold,
      color: t.ink.ivory,
      background: t.chrome.hover,
    },
    '&[data-picked="true"]': {
      borderStyle: "solid",
      borderColor: t.ink.goldBright,
      background: goldTint,
      color: t.ink.ivory,
    },
    "&:focus-visible": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "2PX",
    },
  },
});

export const unverifiedTag = style({
  font: `600 ${t.type.xs}/1 ${t.font.display}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
});

export const subGroup = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: t.space.xs,
    paddingTop: t.space.sm,
  },
]);
