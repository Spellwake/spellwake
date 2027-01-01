import {
  createVar,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";
import {
  buttonSpotlight,
  controlTokens as t,
  dividerBottom,
  dividerRight,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import { RAIL_WIDTH } from "../../messaging/messages-overlay.css";

/** The opaque tone behind a portrait, which its presence dot is cut out of. */
const cutout = createVar();
const glassEdge = t.glass.border;
const glassEdgeHover = "rgba(255, 255, 255, 0.22)";
const ivory = t.ink.ivory;
const ivoryHover = t.ink.ivoryHover;
const ivoryInk = t.ink.inverse;
const ivoryEdgeStrong = "rgba(239, 233, 216, 0.62)";
const mutedInk = t.ink.muted;
const quietInk = t.ink.quiet;
const brassText = t.ink.gold;
const arrive = cssEase(m.ease.arrive);

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

const rise = keyframes({
  from: { opacity: 0, transform: "translateY(-4px)" },
  to: { opacity: 1, transform: "translateY(0)" },
});

/**
 * Messages in the Play dialog's two tones, anchored under the header: the dark
 * chamber lists who to talk to, and the lighter surface holds the conversation.
 */
export const panel = style({
  position: "fixed",
  zIndex: 60,
  top: "84px",
  right: "24px",
  vars: { [cutout]: stage.controlsBg },
  width: "min(880px, calc(100vw - 32px))",
  height: "min(760px, calc(100dvh - 112px))",
  display: "grid",
  gridTemplateColumns: `${RAIL_WIDTH} minmax(0, 1fr)`,
  border: `1px solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  backgroundColor: stage.controlsBg,
  boxShadow: stage.shellShadow,
  overflow: "hidden",
  "@media": {
    [standardMotion]: { animation: `${rise} 160ms ${arrive}` },
  },
});

/** In the phone drawer: one pane at a time, or both when the phone is on its side. */
export const sheet = style({
  vars: { [cutout]: stage.controlsBg },
  flex: 1,
  display: "flex",
  flexDirection: "column",
  minHeight: 0,
  overflow: "hidden",
  background: stage.controlsBg,
  selectors: {
    '&[data-messages-pane="both"]': {
      display: "grid",
      gridTemplateColumns: `${RAIL_WIDTH} minmax(0, 1fr)`,
      gridTemplateRows: "minmax(0, 1fr)",
    },
  },
});

/* Left Named Sidebar ------------------------------------------------------ */

export const sidebar = style([
  dividerRight,
  {
    display: "flex",
    flexDirection: "column",
    minWidth: 0,
    minHeight: 0,
    padding: "0 10px 10px",
    gap: "6px",
    vars: { [cutout]: stage.showcaseBg },
    background: stage.showcaseBg,
  },
]);
globalStyle(`${sheet} > ${sidebar}`, { paddingTop: "2px" });

export const sidebarSheet = style({
  display: "flex",
  flexDirection: "column",
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  padding: "0 12px 12px",
  gap: "6px",
  vars: { [cutout]: stage.showcaseBg },
  background: stage.showcaseBg,
});

export const sidebarCut = style({
  height: "1px",
  width: "100%",
  flexShrink: 0,
  margin: "2px 0",
  background: dividerTokens.cutX,
});

export const sideScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  scrollbarGutter: "stable",
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  padding: "2px 0",
  // The scrollbar takes the rail's own margin, so every row ends on one line.
  marginRight: "-10px",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(255, 255, 255, 0.18) transparent",
  "@media": { [touch]: { marginRight: 0 } },
});

export const sideSectionLabel = style({
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  color: mutedInk,
  padding: "6px 10px 5px",
  userSelect: "none",
});

export const sideItem = style({
  appearance: "none",
  position: "relative",
  width: "100%",
  minHeight: "60px",
  display: "flex",
  alignItems: "center",
  gap: "11px",
  padding: "9px 10px",
  borderRadius: t.radius.lg,
  border: "1px solid transparent",
  background: "transparent",
  color: shellTokens.ink,
  cursor: "pointer",
  textAlign: "left",
  selectors: {
    "&:hover": { background: t.chrome.hover },
    "&:focus-visible": focus,
    '&[aria-current="true"]': {
      vars: { [cutout]: `color-mix(in srgb, white 9%, ${stage.showcaseBg})` },
      background: t.chrome.selected,
      borderColor: t.glass.border,
    },
  },
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
    [standardMotion]: {
      transition: `background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const sideBell = style({
  width: "36px",
  height: "36px",
  borderRadius: "50%",
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  border: "1px solid rgba(215, 183, 124, 0.36)",
  background: "rgba(65, 48, 29, 0.42)",
  color: brassText,
});
globalStyle(`${sideBell} svg`, { width: "16px", height: "16px" });

export const sideMeta = style({
  minWidth: 0,
  flex: 1,
});

export const sideName = style({
  display: "block",
  font: `500 ${t.type.lg}/1.22 ${shellTokens.serif}`,
  color: ivory,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const sideSub = style({
  display: "block",
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: mutedInk,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  marginTop: "2px",
  selectors: {
    '&[data-unread="true"]': {
      color: t.ink.primary,
      fontWeight: 500,
    },
  },
});

export const sideEmpty = style({
  margin: "12px 10px",
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  color: quietInk,
});

export const sideEmptyState = style({
  flex: 1,
  minHeight: "180px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "0 8px",
  "::before": {
    content: '""',
    flex: "2 1 0",
  },
  "::after": {
    content: '""',
    flex: "3 1 0",
  },
});

export const sideFoot = style([
  dividerTop,
  {
    display: "grid",
    gridTemplateColumns: "1fr 1fr",
    gap: "6px",
    paddingTop: "10px",
    flexShrink: 0,
  },
]);

export const sideFootBtn = style({
  appearance: "none",
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  height: "40px",
  padding: "0 12px",
  borderRadius: t.radius.md,
  border: `1px solid ${glassEdge}`,
  background: "rgba(255, 255, 255, 0.04)",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  selectors: {
    "&:hover": {
      borderColor: glassEdgeHover,
      background: "rgba(255, 255, 255, 0.075)",
      color: ivory,
    },
    "&:focus-visible": focus,
    '&[aria-current="true"]': {
      borderColor: ivoryEdgeStrong,
      background: "rgba(239, 233, 216, 0.11)",
      color: ivory,
    },
  },
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
    [standardMotion]: {
      transition: `border-color ${m.duration.feedback}s ${arrive}, background-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
    },
  },
});
globalStyle(`${sideFootBtn} svg`, { width: "16px", height: "16px", flexShrink: 0 });

export const footDot = style({
  top: "-3px",
  right: "-3px",
});

/* Right Main Pane --------------------------------------------------------- */

export const main = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const head = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    gap: "10px",
    height: "64px",
    padding: "0 14px 0 18px",
    flexShrink: 0,
  },
]);

globalStyle(`${sidebar} > ${head}`, { margin: "0 -10px 6px" });
globalStyle(`${sidebarSheet} > ${head}`, { margin: "0 -12px 4px" });
// Alone on a phone, a pane names itself on the dark tone and works on the light one.
globalStyle(`${sheet}[data-messages-pane="content"] ${head}`, {
  background: stage.showcaseBg,
  vars: { [cutout]: stage.showcaseBg },
});

export const clearButton = style({
  appearance: "none",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  borderRadius: t.radius.pill,
  padding: "7px 14px",
  background: "rgba(255, 255, 255, 0.04)",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  selectors: {
    "&:hover": {
      borderColor: glassEdgeHover,
      background: "rgba(255, 255, 255, 0.08)",
      color: ivory,
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const headProfileBtn = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flex: 1,
  minWidth: 0,
  padding: "2px 4px 2px 0",
  border: 0,
  borderRadius: t.radius.md,
  background: "transparent",
  color: "inherit",
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    "&:hover": { background: "rgba(255, 255, 255, 0.04)" },
    "&:focus-visible": focus,
  },
});

export const headText = style({
  flex: 1,
  minWidth: 0,
});

/** Holds the drawer's floating close button clear of the control before it. */
export const closeRoom = style({
  width: TOUCH_TARGET,
  flexShrink: 0,
});

export const title = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.15 ${shellTokens.serif}`,
  color: ivory,
  overflowWrap: "anywhere",
});

export const relation = style({
  display: "flex",
  alignItems: "center",
  gap: "5px",
  margin: "2px 0 0",
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: mutedInk,
});

export const iconButton = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "34px",
  height: "34px",
  flexShrink: 0,
  border: 0,
  borderRadius: t.radius.md,
  background: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(255, 255, 255, 0.08)",
      color: ivory,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.4, cursor: "default" },
  },
  "@media": {
    [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET },
  },
});
globalStyle(`${iconButton} svg`, { width: "18px", height: "18px" });

/* Thread Body & Bubbles --------------------------------------------------- */

export const body = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  scrollbarGutter: "stable",
  padding: "14px 16px 10px",
  display: "flex",
  flexDirection: "column",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(255, 255, 255, 0.18) transparent",
});

export const day = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  margin: "12px 0 10px",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  letterSpacing: "0.02em",
  color: quietInk,
  selectors: {
    "&:first-child": { marginTop: "2px" },
    "&::before, &::after": {
      content: '""',
      flex: 1,
      height: "1px",
      background: dividerTokens.cutX,
    },
  },
});

export const message = style({
  display: "grid",
  gridTemplateColumns: "var(--chat-avatar-size, 30px) minmax(0, 1fr)",
  gridTemplateRows: "auto auto",
  alignItems: "end",
  columnGap: "10px",
  margin: "0 0 10px",
  position: "relative",
  selectors: {
    '&[data-grouped="true"]': { marginBottom: "3px" },
    '&[data-has-reactions="true"]': { marginBottom: "9px" },
  },
});

export const mine = style({
  gridTemplateColumns: "minmax(0, 1fr)",
});

export const avatarSpacer = style({
  gridColumn: 1,
  gridRow: 1,
  width: "var(--chat-avatar-size, 30px)",
  height: "1px",
});

export const avatarTrigger = style({
  gridColumn: 1,
  gridRow: 1,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "var(--chat-avatar-size, 30px)",
  height: "var(--chat-avatar-size, 30px)",
  padding: 0,
  border: 0,
  background: "transparent",
  borderRadius: "50%",
  cursor: "default",
  flexShrink: 0,
});

export const avatarTriggerInteractive = style({
  cursor: "pointer",
});

export const senderLabel = style({
  margin: "4px 0 3px calc(var(--chat-avatar-size, 30px) + 10px)",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: mutedInk,
});

export const portraitPlaceholder = style({
  display: "inline-block",
  borderRadius: "50%",
  flexShrink: 0,
  border: "1px solid rgba(255, 255, 255, 0.1)",
  background: "rgba(255, 255, 255, 0.05)",
});

export const portraitSlot = style({
  position: "relative",
  display: "inline-flex",
  flexShrink: 0,
});

/** Bottom-right (4:30) friend presence dot: emerald online, amber away, hollow slate-gray offline. */
export const presenceDot = style({
  position: "absolute",
  right: "0px",
  bottom: "0px",
  zIndex: 3,
  width: "9px",
  height: "9px",
  borderRadius: "50%",
  boxSizing: "content-box",
  border: `2px solid ${cutout}`,
  pointerEvents: "none",
  selectors: {
    '&[data-presence="online"]': {
      background:
        "radial-gradient(circle at 35% 32%, #86efac 0%, #4ade80 48%, #22c55e 100%)" /* token-allow: online presence dot emerald highlight */,
      boxShadow:
        "0 0 6px rgba(74, 222, 128, 0.42)" /* token-allow: subtle online presence glow */,
    },
    '&[data-presence="away"]': {
      background:
        "radial-gradient(circle at 35% 32%, #fde68a 0%, #f5b942 52%, #d98a16 100%)" /* token-allow: away presence dot warm amber */,
      boxShadow:
        "0 0 5px rgba(245, 185, 66, 0.34)" /* token-allow: subtle away presence glow */,
    },
    '&[data-presence="offline"]': {
      background:
        "#141923" /* token-allow: hollow offline presence dot interior */,
      boxShadow:
        "inset 0 0 0 2px #727a88" /* token-allow: hollow offline presence ring */,
    },
  },
  "@media": {
    "(forced-colors: active)": {
      borderColor: "Canvas",
    },
  },
});

export const presenceText = style({
  selectors: {
    '&[data-presence="online"]': {
      color: t.status.liveInk,
    },
    '&[data-presence="away"]': {
      color: t.status.warningInk,
    },
    '&[data-presence="offline"]': {
      color: mutedInk,
    },
  },
});

export const bubbleLine = style({
  gridColumn: 2,
  gridRow: 1,
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  maxWidth: "88%",
  justifySelf: "start",
  minWidth: 0,
  selectors: {
    [`${mine} &`]: {
      gridColumn: 1,
      justifySelf: "end",
      flexDirection: "row-reverse",
    },
  },
});

export const bubble = style({
  minWidth: 0,
  maxWidth: "100%",
  padding: "10px 15px",
  borderRadius: "16px 16px 16px 6px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  background: "rgba(255, 255, 255, 0.065)",
  color: ivory,
  font: `400 ${t.type.md}/1.42 ${t.font.face}`,
  whiteSpace: "pre-wrap",
  overflowWrap: "anywhere",
  selectors: {
    '&[data-pos="first"]': { borderRadius: "16px 16px 16px 6px" },
    '&[data-pos="middle"]': { borderRadius: "6px 16px 16px 6px" },
    '&[data-pos="last"]': { borderRadius: "6px 16px 16px 16px" },
    [`${mine} &`]: {
      borderRadius: "16px 16px 6px 16px",
      background: "linear-gradient(180deg, #2b6be6 0%, #1e54c4 100%)",
      borderColor: "rgba(147, 197, 253, 0.3)",
      boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.14)",
      color: t.ink.primary,
    },
    [`${mine} &[data-pos="first"]`]: { borderRadius: "16px 16px 6px 16px" },
    [`${mine} &[data-pos="middle"]`]: { borderRadius: "16px 6px 6px 16px" },
    [`${mine} &[data-pos="last"]`]: { borderRadius: "16px 6px 16px 16px" },
  },
});

/* Option A: Quiet Reaction Trigger, Sculpted 6-Emoji Pill & Under-Bubble Chips */

export const reactionTrigger = style({
  appearance: "none",
  width: "26px",
  height: "26px",
  borderRadius: "50%",
  border: 0,
  background: "transparent",
  color: mutedInk,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  padding: 0,
  flexShrink: 0,
  cursor: "pointer",
  opacity: 0,
  pointerEvents: "none",
  selectors: {
    [`${message}:hover &`]: {
      opacity: 1,
      pointerEvents: "auto",
    },
    [`${message}:focus-within &`]: {
      opacity: 1,
      pointerEvents: "auto",
    },
    '&[aria-expanded="true"]': {
      opacity: 1,
      pointerEvents: "auto",
      color: t.ink.goldBright,
      background: "rgba(215, 183, 124, 0.16)",
    },
    "&:hover": {
      color: t.ink.goldBright,
      background: "rgba(255, 255, 255, 0.09)",
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [touch]: {
      // Touch devices reveal the 6-emoji bar via long-press on the bubble.
      display: "none",
    },
    [standardMotion]: {
      transition: `opacity 130ms ${arrive}, color 130ms ${arrive}, background-color 130ms ${arrive}`,
    },
  },
});

export const reactionPicker = style({
  position: "absolute",
  bottom: "calc(100% + 6px)",
  left: 0,
  zIndex: 40,
  display: "inline-flex",
  alignItems: "center",
  gap: "2px",
  padding: "4px 5px",
  borderRadius: t.radius.pill,
  background: t.glass.opaque,
  border: `1px solid ${t.color.formEdge}`,
  boxShadow: `${t.shadow.card}, inset 0 1px 0 rgba(255, 255, 255, 0.08)`,
  selectors: {
    [`${mine} &`]: {
      left: "auto",
      right: 0,
    },
    '&[data-side="bottom"]': {
      bottom: "auto",
      top: "calc(100% + 6px)",
    },
  },
});

export const reactionPickerBtn = style({
  appearance: "none",
  width: "28px",
  height: "28px",
  borderRadius: "50%",
  border: "1px solid transparent",
  background: "transparent",
  display: "inline-grid",
  placeItems: "center",
  padding: 0,
  fontSize: t.type.xs,
  lineHeight: 1,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      transform: "scale(1.18)",
      background: "rgba(255, 255, 255, 0.09)",
    },
    '&[aria-pressed="true"]': {
      background: "rgba(65, 48, 29, 0.62)",
      borderColor: "rgba(215, 183, 124, 0.56)",
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [touch]: {
      width: "34px",
      height: "34px",
      fontSize: t.type.sm,
    },
    [standardMotion]: {
      transition: `transform 110ms ${arrive}, background-color 110ms ${arrive}, border-color 110ms ${arrive}`,
    },
  },
});

export const reactionRow = style({
  gridColumn: 2,
  gridRow: 2,
  display: "flex",
  flexWrap: "wrap",
  gap: "5px",
  marginTop: "5px",
  justifySelf: "start",
  selectors: {
    [`${mine} &`]: {
      gridColumn: 1,
      justifySelf: "end",
      justifyContent: "flex-end",
    },
  },
});

export const reactionChip = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  height: "26px",
  padding: "0 9px",
  borderRadius: t.radius.pill,
  border: "1px solid rgba(255, 255, 255, 0.12)",
  background: "rgba(255, 255, 255, 0.055)",
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      background: "rgba(255, 255, 255, 0.1)",
      borderColor: "rgba(255, 255, 255, 0.22)",
    },
    "&:active": {
      transform: "scale(0.96)",
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color 120ms ${arrive}, border-color 120ms ${arrive}, transform 100ms ${arrive}`,
    },
  },
});

export const reactionChipActive = style({
  background: "rgba(65, 48, 29, 0.52)",
  borderColor: "rgba(215, 183, 124, 0.52)",
  color: t.ink.goldBright,
  boxShadow: "inset 0 1px 0 rgba(255, 232, 188, 0.12)",
  selectors: {
    "&:hover": {
      background: "rgba(77, 57, 34, 0.64)",
      borderColor: "rgba(215, 183, 124, 0.68)",
    },
  },
});

export const reactionEmoji = style({
  fontSize: t.type.xs,
  lineHeight: 1,
});

export const reactionCount = style({
  fontVariantNumeric: "tabular-nums",
});

/* Inline Invite & Request Cards ------------------------------------------- */

export const card = style({
  margin: "0 0 10px 38px",
  padding: "12px 14px",
  border: `1px solid ${glassEdge}`,
  borderRadius: t.radius.lg,
  background: t.glass.recessed,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  flexWrap: "wrap",
});

export const cardIncomingRow = style({
  display: "grid",
  gridTemplateColumns: "var(--chat-avatar-size, 30px) minmax(0, 1fr)",
  alignItems: "end",
  gap: "0 10px",
  margin: "0 0 10px",
});

export const cardMineRow = style({
  display: "flex",
  justifyContent: "flex-end",
  margin: "0 0 10px",
});

export const cardTheirs = style({
  padding: "12px 14px",
  border: `1px solid ${glassEdge}`,
  borderRadius: "16px 16px 16px 6px",
  background: t.glass.recessed,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  flexWrap: "wrap",
  minWidth: 0,
  width: "100%",
});

export const cardMine = style({
  padding: "12px 14px",
  border: "1px solid rgba(147, 197, 253, 0.22)",
  borderRadius: "16px 16px 6px 16px",
  background:
    "linear-gradient(180deg, rgba(43, 107, 230, 0.16) 0%, rgba(30, 84, 196, 0.12) 100%)",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  flexWrap: "wrap",
  minWidth: 0,
  width: "min(100%, 390px)",
});

export const requestCard = style([card, { marginLeft: 0 }]);

export const cardInfo = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minWidth: 0,
  flex: "1 1 210px",
});

export const cardIcon = style({
  width: "34px",
  height: "34px",
  borderRadius: "50%",
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  border: "1px solid rgba(215, 183, 124, 0.32)",
  background: "rgba(65, 48, 29, 0.28)",
  color: brassText,
});
globalStyle(`${cardIcon} svg`, { width: "16px", height: "16px" });

export const cardTitle = style({
  display: "block",
  font: `500 ${t.type.lg}/1.22 ${shellTokens.serif}`,
  color: ivory,
});

export const cardDetail = style({
  display: "block",
  marginTop: "2px",
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: mutedInk,
});

export const cardActions = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  flexShrink: 0,
  marginLeft: "auto",
});

export const pillPrimary = style([
  buttonSpotlight,
  {
    appearance: "none",
    border: 0,
    borderRadius: t.radius.pill,
    padding: "9px 16px",
    background: ivory,
    color: ivoryInk,
    font: `600 ${t.type.sm}/1 ${t.font.face}`,
    cursor: "pointer",
    whiteSpace: "nowrap",
    boxShadow: t.shadow.card,
    transition:
      "background 140ms ease, box-shadow 140ms ease, transform 120ms ease",
    selectors: {
      "&:hover:not(:disabled)": {
        background: ivoryHover,
        boxShadow: t.shadow.panel,
      },
      "&:enabled:active": { transform: "scale(.98)" },
      "&:focus-visible": focus,
      "&:disabled": { opacity: 0.45, cursor: "default" },
    },
    "@media": {
      [touch]: { minHeight: TOUCH_TARGET },
    },
  },
]);

export const pillGhost = style([
  buttonSpotlight,
  {
    appearance: "none",
    border: "1px solid rgba(255, 255, 255, 0.14)",
    borderRadius: t.radius.pill,
    padding: "8px 15px",
    background: "rgba(255, 255, 255, 0.04)",
    color: t.ink.secondary,
    font: `500 ${t.type.sm}/1 ${t.font.face}`,
    cursor: "pointer",
    whiteSpace: "nowrap",
    transition:
      "border-color 140ms ease, background 140ms ease, color 140ms ease, transform 120ms ease",
    selectors: {
      "&:hover:not(:disabled)": {
        borderColor: glassEdgeHover,
        background: "rgba(255, 255, 255, 0.08)",
        color: ivory,
      },
      "&:enabled:active": { transform: "scale(.98)" },
      "&:focus-visible": focus,
      "&:disabled": { opacity: 0.45, cursor: "default" },
    },
    "@media": {
      [touch]: { minHeight: TOUCH_TARGET },
    },
  },
]);

export const cardOutcome = style({
  margin: 0,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  color: mutedInk,
});

/* Composer & Status Bars -------------------------------------------------- */

export const composerWrap = style({
  padding: "8px 14px 14px",
  flexShrink: 0,
});

export const composer = style({
  display: "flex",
  alignItems: "flex-end",
  gap: "8px",
  minHeight: "46px",
  padding: "5px 5px 5px 16px",
  border: `1px solid ${t.color.fieldEdge}`,
  borderRadius:
    "23px" /* token-allow: half the one-line height, so a grown draft is a card and not an oval */,
  background: t.color.field,
  selectors: {
    "&:focus-within": { borderColor: t.chrome.selectedBorder },
  },
});

export const textarea = style({
  flex: 1,
  minWidth: 0,
  maxHeight: "120px",
  minHeight: "34px",
  padding: "6px 0",
  border: 0,
  background: "transparent",
  color: ivory,
  font: `400 ${t.type.md}/22px ${t.font.face}`,
  resize: "none",
  outline: "none",
  overflowY: "hidden",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(255, 255, 255, 0.18) transparent",
  selectors: {
    "&::placeholder": { color: quietInk },
    "&:disabled": { opacity: 0.5 },
  },
});

export const sendButton = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "34px",
  height: "34px",
  flexShrink: 0,
  border: 0,
  borderRadius: "50%",
  background: ivory,
  color: ivoryInk,
  cursor: "pointer",
  transform: "scale(1)",
  opacity: 1,
  selectors: {
    "&:hover:not(:disabled)": {
      background: ivoryHover,
    },
    "&:active:not(:disabled)": {
      transform: "scale(0.93)",
    },
    "&:focus-visible": focus,
    "&:disabled": {
      background: "rgba(255, 255, 255, 0.08)",
      color: quietInk,
      opacity: 0.55,
      cursor: "default",
    },
  },
  "@media": {
    [standardMotion]: {
      transition:
        "background-color 160ms ease, color 160ms ease, opacity 160ms ease",
    },
  },
});
globalStyle(`${sendButton} svg`, {
  width: "15px",
  height: "15px",
  display: "block",
});

export const statusBar = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  margin: "0 14px 12px",
  padding: "10px 14px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.divider}`,
  background: t.glass.recessed,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  color: mutedInk,
});

export const statusText = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
});

/* Lists (Updates, Requests, Find People) ---------------------------------- */

export const list = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  margin: 0,
  // The reserved scrollbar makes up the rest of the right margin.
  padding: "12px 4px 14px 14px",
  listStyle: "none",
  overflowY: "auto",
  scrollbarGutter: "stable",
  minHeight: 0,
  flex: 1,
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(255, 255, 255, 0.18) transparent",
  "@media": { [touch]: { paddingRight: "14px" } },
});

export const row = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  width: "100%",
  padding: "10px 12px",
  border: `1px solid ${t.glass.divider}`,
  borderRadius: t.radius.lg,
  background: t.glass.recessed,
  color: ivory,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    "&:hover": {
      borderColor: glassEdgeHover,
      background: t.chrome.hover,
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
    [standardMotion]: {
      transition: `background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const rowStill = style({
  cursor: "default",
  selectors: {
    "&:hover": {
      borderColor: t.glass.divider,
      background: t.glass.recessed,
    },
  },
});

export const requestRow = style([
  row,
  {
    cursor: "default",
    justifyContent: "space-between",
  },
]);

export const requestIdentity = style({
  appearance: "none",
  border: 0,
  padding: 0,
  background: "transparent",
  color: "inherit",
  textAlign: "left",
  cursor: "pointer",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  flex: 1,
  borderRadius: t.radius.md,
  selectors: {
    "&:focus-visible": focus,
  },
});

export const findActionBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  flexShrink: 0,
  borderRadius: t.radius.md,
  border: `1px solid ${glassEdge}`,
  background: "rgba(255, 255, 255, 0.04)",
  color: t.ink.secondary,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: glassEdgeHover,
      background: "rgba(255, 255, 255, 0.09)",
      color: ivory,
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
  },
  "@media": {
    [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET },
    [standardMotion]: {
      transition: `border-color ${m.duration.feedback}s ${arrive}, background-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const rowBody = style({
  minWidth: 0,
  flex: 1,
});

export const rowName = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "4px",
  font: `500 ${t.type.lg}/1.25 ${shellTokens.serif}`,
  color: ivory,
  overflowWrap: "anywhere",
});

export const inlineCoin = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  fontVariantNumeric: "tabular-nums",
  color: brassText,
  whiteSpace: "nowrap",
});

export const inlineCoinIcon = style({
  width: "16px",
  height: "16px",
  display: "block",
  flexShrink: 0,
});

export const rowLine = style({
  display: "block",
  marginTop: "2px",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: mutedInk,
});

export const rowTrail = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  marginLeft: "auto",
  color: quietInk,
  flexShrink: 0,
});
globalStyle(`${rowTrail} svg`, { width: "16px", height: "16px" });

export const updateIcon = style({
  display: "grid",
  placeItems: "center",
  width: "38px",
  height: "38px",
  flexShrink: 0,
  borderRadius: "50%",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "rgba(65, 48, 29, 0.24)",
  color: brassText,
  selectors: {
    '&[data-new="true"]': {
      borderColor: "rgba(243, 203, 119, 0.56)",
      background: "rgba(65, 48, 29, 0.44)",
      color: t.ink.goldBright,
    },
  },
});
globalStyle(`${updateIcon} svg`, { width: "17px", height: "17px" });

export const search = style({
  padding: "12px 14px 2px",
  flexShrink: 0,
});

export const empty = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "12px",
  margin: 0,
  padding: "20px 18px",
  font: `400 ${t.type.md}/1.4 ${t.font.face}`,
  color: mutedInk,
  textAlign: "center",
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

export const imprintIcon = style({
  width: "108px",
  height: "108px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  border: "1px solid rgba(255, 255, 255, 0.03)",
  background: "rgba(0, 0, 0, 0.12)",
  boxShadow:
    "inset 0 2px 8px rgba(0, 0, 0, 0.34), 0 1px 0 rgba(255, 255, 255, 0.025)",
  color: "rgba(239, 233, 216, 0.065)",
});
globalStyle(`${imprintIcon} svg`, { width: "48px", height: "48px" });

export const quiet = style({
  margin: 0,
  padding: "16px",
  font: `400 ${t.type.md}/1.4 ${t.font.face}`,
  color: mutedInk,
  textAlign: "center",
});

const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  display: "inline-block",
  width: "20px",
  height: "20px",
  borderRadius: "50%",
  border: "2.5px solid rgba(255, 255, 255, 0.16)",
  borderTopColor: ivory,
  "@media": {
    [standardMotion]: { animation: `${spin} 0.9s linear infinite` },
  },
});
