import { createVar, globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerLeft,
} from "@spellwake/ui/tokens";
import { glassSurface, TOUCH_TARGET, touch } from "./glass.css";
import { headerBox, shellTokens } from "./shell.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const compactLandscape =
  ':root[data-shell="compact"][data-orientation="landscape"] &';
const safe = (side: "top" | "right" | "bottom" | "left", minimum: string) =>
  `max(${minimum}, env(safe-area-inset-${side}, 0px))`;

/* Focus frame: one task, one header. ------------------------------------- */

export const taskHeader = style([
  dividerBottom,
  {
    ...glassSurface,
    position: "relative",
    zIndex: 2,
    flexShrink: 0,
    minHeight: shellTokens.headerHeight,
    display: "flex",
    alignItems: "center",
    gap: "22px",
    paddingBlock: "10px",
    paddingInline: `${safe("left", "22px")} ${safe("right", "22px")}`,
    selectors: {
      [compact]: {
        gap: "12px",
        paddingTop: `calc(10px + env(safe-area-inset-top, 0px))`,
        paddingInline: `${safe("left", "14px")} ${safe("right", "14px")}`,
      },
    },
  },
]);
export const taskTitleRow = style([
  dividerLeft,
  {
    flex: 1,
    minWidth: 0,
    display: "flex",
    alignItems: "center",
    gap: "10px",
    paddingLeft: "22px",
    selectors: {
      [compact]: { paddingLeft: "12px" },
      '&[data-no-back="true"]': { paddingLeft: 0 },
      [`${compact}[data-no-back="true"]`]: { paddingLeft: 0 },
      '&[data-no-back="true"]::before': { display: "none" },
    },
  },
]);
const titleType = {
  font: `400 ${t.type.hero}/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
} as const;
export const taskTitle = style({
  ...titleType,
  minWidth: 0,
  margin: 0,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: { [compact]: { fontSize: t.type.display } },
});
/** Editing happens where the title sits, in the title's own type, with no added box. */
export const taskTitleInput = style({
  ...titleType,
  flex: 1,
  minWidth: 0,
  padding: 0,
  border: 0,
  borderBottom: `1px solid ${shellTokens.line}`,
  background: "transparent",
  outline: "none",
  selectors: { [compact]: { fontSize: t.type.display } },
});
export const taskRename = style({
  appearance: "none",
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  width: "40px",
  height: "40px",
  padding: 0,
  border: 0,
  borderRadius: t.radius.md,
  background: "transparent",
  color: shellTokens.ink,
  cursor: "pointer",
  "@media": {
    [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET },
  },
  selectors: {
    "&:hover": { color: shellTokens.active },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
export const taskActions = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  flexShrink: 0,
  selectors: { [compact]: { gap: "10px" } },
});
export const taskUtilities = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  flexShrink: 0,
  selectors: {
    '&[data-divided="true"]': {
      paddingLeft: "26px",
    },
    '&[data-divided="true"]::before': {
      content: '""',
      position: "absolute",
      left: 0,
      top: "50%",
      height: "46px",
      width: "1px",
      transform: "translateY(-50%)",
      background:
        "linear-gradient(180deg, transparent 0%, rgba(248, 234, 204, 0.44) 50%, transparent 100%)",
    },
    [`${compact}&[data-divided="true"]`]: {
      paddingLeft: "18px",
    },
  },
});
globalStyle(`${taskUtilities} > div`, {
  marginLeft: 0,
});

/* Immersive frame: the screen is the stage, controls float. --------------- */

/** Height the screen reserves along the bottom edge, such as a hand of cards. */
export const trayHeight = createVar();

export const immersive = style({
  position: "relative",
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  // Clipped, not hidden, so focus on a control near an edge cannot scroll the scene.
  overflow: "clip",
  isolation: "isolate",
  fontFamily: shellTokens.serif,
});
export const immersiveStage = style({
  position: "absolute",
  inset: 0,
  // Shade the bright table edge behind the header. Leave the play area and hit targets clear.
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      inset: "0 0 auto",
      height: "min(180px, 32dvh)",
      background: `linear-gradient(to bottom, ${t.glass.panel}, ${t.glass.recessed} 38%, transparent)`,
      pointerEvents: "none",
    },
  },
});
export const hudLeading = style({
  position: "absolute",
  zIndex: 3,
  top: safe("top", "14px"),
  left: safe("left", "16px"),
  display: "flex",
  alignItems: "center",
  gap: "12px",
});
export const hudTrailing = style([
  headerBox,
  {
    position: "absolute",
    zIndex: 3,
    top: 0,
    right: 0,
    pointerEvents: "none",
  },
]);
/** Clear the utility row and its minimum touch height in compact layouts. */
export const compactContentTop = `calc(env(safe-area-inset-top, 0px) + max(${shellTokens.compactBar}, ${TOUCH_TARGET}) + 8px)`;
const rowFade =
  "linear-gradient(90deg,transparent 0,#000 14px,#000 calc(100% - 14px),transparent 100%)";
/** Strictly centered player seat plaques along top-center (Overview button hangs to the left). */
export const hudPlayers = style({
  position: "absolute",
  zIndex: 2,
  top: safe("top", "12px"),
  left: "136px",
  right: "136px",
  display: "flex",
  alignItems: "flex-start",
  justifyContent: "center",
  paddingBlock: "6px 12px",
  paddingInline: 0,
  overflow: "visible",
  pointerEvents: "none",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    // An upright phone has no room beside the corner controls, so seats take their own row.
    [compactPortrait]: {
      top: `calc(${safe("top", "14px")} + 62px)`,
      left: 0,
      right: 0,
      justifyContent: "flex-start",
      paddingInline: "14px",
      overflowX: "auto",
      overscrollBehaviorX: "contain",
      scrollbarWidth: "none",
      WebkitMaskImage: rowFade,
      maskImage: rowFade,
      pointerEvents: "auto",
    },
    // On its side, a phone gives the right edge to the turn panel, so seats stop short of it.
    [compactLandscape]: {
      left: "126px",
      right: "292px",
      justifyContent: "flex-start",
      overflowX: "auto",
      scrollbarWidth: "none",
      pointerEvents: "auto",
    },
  },
});
/** Turn state, secondary zone chips, and offered actions docked at bottom-right. */
export const hudSide = style({
  position: "absolute",
  zIndex: 2,
  top: "auto",
  bottom: safe("bottom", "18px"),
  right: safe("right", "18px"),
  width: "280px",
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "9px",
  pointerEvents: "none",
  selectors: {
    // Upright, the actions sit above the tray where a thumb reaches them.
    [compactPortrait]: {
      top: "auto",
      left: safe("left", "16px"),
      width: "auto",
      bottom: `calc(${trayHeight} + 14px)`,
      alignItems: "stretch",
    },
    // The global controls keep their header position, even on a short screen.
    [compactLandscape]: {
      top: compactContentTop,
      bottom: "auto",
      width: "264px",
    },
  },
});
// Re-enable pointer events on direct HUD children while keeping empty rail regions click-through.
globalStyle(`${hudPlayers} > *, ${hudSide} > *`, {
  pointerEvents: "auto",
});
// Upright, the turn panel spans the screen with the actions beneath it.
globalStyle(
  `:root[data-shell="compact"][data-orientation="portrait"] ${hudSide} > section`,
  { maxWidth: "none" },
);
// Library match controls are sized for a pointer. Touch screens keep every one a fingertip tall and wide.
globalStyle(`${hudPlayers} button, ${hudSide} button`, {
  "@media": {
    [touch]: { minWidth: TOUCH_TARGET, minHeight: TOUCH_TARGET },
  },
});
export const hudTray = style({
  position: "absolute",
  zIndex: 1,
  insetInline: 0,
  bottom: 0,
  height: trayHeight,
  paddingBottom: "env(safe-area-inset-bottom, 0px)",
});
