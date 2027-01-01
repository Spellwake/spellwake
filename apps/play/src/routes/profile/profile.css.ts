import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as tokens,
} from "@spellwake/ui/tokens";
import * as stage from "../../components/stage-dialog.css";

const { narrow, short } = stage;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* ── Shell: the player's chamber beside their season ── */

export const shell = style([
  stage.splitShell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(880px, 92vw)" },
    },
  },
]);
// On a phone the chamber reaches the drawer's top edge, under its handle.
globalStyle(`${shell}[data-presentation="drawer"] > [data-dialog-body]`, {
  borderRadius: "19px 19px 0 0",
});
globalStyle(`${shell}[data-presentation="drawer"] > span:first-child`, {
  position: "absolute",
  zIndex: 5,
  top: 0,
});
// The close button stays above the chamber as it slides beneath.
globalStyle(`${shell} > header`, { zIndex: 5 });

export const split = style([
  stage.split,
  {
    gridTemplateColumns: "minmax(0, 0.84fr) minmax(0, 1.16fr)",
    gridTemplateRows: "minmax(0, 1fr)",
    height: "min(580px, calc(100dvh - 48PX))",
    "@media": {
      [narrow]: {
        gridTemplateColumns: "minmax(0, 1fr)",
        gridTemplateRows: "auto auto",
        height: "auto",
      },
      // The ranks scroll inside their card, clear of the close button.
      [short]: { height: "calc(100dvh - 30PX)" },
    },
  },
]);

export const showcase = style([
  stage.showcase,
  {
    padding: "28px 28px 30px",
    textAlign: "center",
    userSelect: "none",
    WebkitUserSelect: "none",
    "@media": {
      [narrow]: { padding: "30px 22px 24px" },
      // The pane beside it scrolls by itself here, so nothing has to stick.
      [short]: {
        position: "relative",
        maxHeight: "none",
        padding: "20px 20px 18px",
      },
    },
  },
]);

/** Takes the room above the name, so the seal sits at the chamber's centre. */
export const seal = style({
  position: "relative",
  zIndex: 2,
  flex: "1 1 auto",
  minHeight: 0,
  display: "grid",
  placeItems: "center",
});

export const identity = style({
  position: "relative",
  zIndex: 3,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  maxWidth: "100%",
});

export const username = style({
  margin: 0,
  maxWidth: "100%",
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${tokens.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
  "@media": {
    [narrow]: { fontSize: t.type.xl },
    [short]: { fontSize: t.type.xl },
  },
});

/** Where things stand with this player, or the tier they support at. */
export const detail = style({
  margin: 0,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.35 ${t.font.face}`,
  selectors: { '&[data-tone="patron"]': { color: t.ink.gold } },
});

export const loading = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "20px",
});

/* ── What you can do with this player ── */

export const actions = style({
  position: "relative",
  zIndex: 3,
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  marginTop: "22px",
  "@media": {
    [narrow]: { marginTop: "16px" },
    [short]: { marginTop: "12px" },
  },
});

export const action = style({
  selectors: { "&&": { flex: "1 1 0", minWidth: 0, paddingInline: "14px" } },
});

/** A round companion to the pill beside it. */
export const moreAction = style({
  selectors: {
    "&&": { flexShrink: 0, width: t.size.control, paddingInline: 0 },
  },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minWidth: "44PX" } } },
  },
});
globalStyle(`${moreAction} svg`, {
  width: t.size.icon,
  height: t.size.icon,
  display: "block",
});

/* ── Season ranks ── */

export const pane = style({
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  minWidth: 0,
  minHeight: 0,
  padding: "28px 30px 30px",
  background: tokens.controlsBg,
  "@media": {
    [narrow]: { padding: "22px 22px 24px" },
    [short]: { padding: "26px 24px 20px", gap: "14px" },
  },
});

export const paneHeader = style({
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  paddingInlineEnd: "40px",
});

export const paneTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
});

export const recordSummary = style({
  margin: 0,
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.35 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

/** A recessed card that scrolls once a player has more formats than fit. */
export const ranks = style({
  flex: "0 1 auto",
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  borderRadius: t.radius.lg,
  border: `1px solid ${tokens.paneDivider}`,
  backgroundColor: t.glass.recessed,
  selectors: {
    "&:focus-visible": focus,
    '&[data-empty="true"]': {
      flex: "1 1 auto",
      display: "grid",
      placeItems: "center",
      padding: "24px 20px",
      minHeight: "220px",
    },
  },
  "@media": {
    [narrow]: { overflowY: "visible" },
  },
});

/** One set of columns for every format, so tiers and ratings line up. */
export const rankList = style({
  listStyle: "none",
  margin: 0,
  padding: "2px 18px",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto auto",
  columnGap: "16px",
});

export const rankRow = style({
  position: "relative",
  gridColumn: "1 / -1",
  display: "grid",
  gridTemplateColumns: "subgrid",
  alignItems: "center",
  minHeight: "62px",
  paddingBlock: "10px",
  selectors: {
    "& + &::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const rankFormat = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const formatName = style({
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
  overflowWrap: "anywhere",
});

export const record = style({
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

export const tierPill = style({
  justifySelf: "end",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "28px",
  padding: "0 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.chrome.hover,
  color: t.ink.secondary,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-tier="bronze"]': {
      borderColor: "rgba(227, 166, 115, 0.38)",
      backgroundColor: "rgba(205, 133, 74, 0.14)",
      color: "#ebb485", // token-allow: bronze rank tier
    },
    '&[data-tier="silver"]': {
      borderColor: "rgba(206, 218, 232, 0.36)",
      backgroundColor: "rgba(186, 202, 224, 0.12)",
      color: "#dce6f2", // token-allow: silver rank tier
    },
    '&[data-tier="gold"]': {
      borderColor: "rgba(240, 204, 124, 0.44)",
      backgroundColor: "rgba(232, 188, 98, 0.15)",
      color: "#f5d78c", // token-allow: gold rank tier
    },
    '&[data-tier="platinum"]': {
      borderColor: "rgba(142, 224, 207, 0.42)",
      backgroundColor: "rgba(114, 204, 186, 0.14)",
      color: "#9ef2df", // token-allow: platinum rank tier
    },
    '&[data-tier="diamond"]': {
      borderColor: "rgba(144, 200, 255, 0.44)",
      backgroundColor: "rgba(110, 178, 245, 0.15)",
      color: "#a8d8ff", // token-allow: diamond rank tier
    },
    '&[data-tier="mythic"]': {
      borderColor: "rgba(228, 166, 255, 0.46)",
      backgroundColor: "rgba(214, 134, 242, 0.16)",
      color: "#f0beff", // token-allow: mythic rank tier
    },
    '&[data-tier="unranked"]': { color: t.ink.muted, fontWeight: 500 },
  },
});

export const rating = style({
  color: t.ink.primary,
  font: `600 ${t.type.md}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "end",
});

export const note = style({
  margin: 0,
  color: t.ink.muted,
  font: `400 ${t.type.md}/1.4 ${t.font.face}`,
  textAlign: "center",
});

export const skeleton = style({
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  marginTop: "18px",
  padding: "22px 18px",
  borderRadius: t.radius.lg,
  border: `1px solid ${tokens.paneDivider}`,
  backgroundColor: t.glass.recessed,
});

/* ── Nobody to show ── */

export const unavailableShell = style([
  stage.shell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(460px, 90vw)" },
    },
  },
]);
globalStyle(`${unavailableShell} > [data-dialog-body]`, { padding: 0 });

export const unavailable = style({
  margin: 0,
  padding: "56px 48px",
  textAlign: "center",
  background: tokens.showcaseFallbackBg,
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.3 ${t.font.display}`,
  letterSpacing: "-0.01em",
});
