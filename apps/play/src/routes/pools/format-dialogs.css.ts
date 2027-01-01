import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { settleTransition, standardMotion } from "@spellwake/ui/motion";
import {
  controls as pane,
  shell,
  short,
  showcase as chamber,
  split as panes,
  splitShell,
} from "../../components/stage-dialog.css";
import * as pools from "./pools.css";

/** Too narrow for two panes, unless the window is short enough to need them. */
const phone = "(max-width: 600px), (max-width: 740px) and (min-height: 471px)";

/** Link format: one field and one action. */
export const link = style([shell, {}]);
globalStyle(`${link} > [data-dialog-body]`, { padding: "22px 22px 8px" });
globalStyle(`${link} > footer::before`, { display: "none" });
export const linkAction = style({ width: "100%" });

export const editor = style([
  splitShell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(1000px, 94vw)" },
    },
  },
]);
globalStyle(`${editor} > [data-dialog-body]`, {
  "@media": { [phone]: { overflowY: "auto" } },
});

/** One height for every tab, so choosing one never moves the actions. */
export const split = style([
  panes,
  {
    gridTemplateColumns: "minmax(0, 0.8fr) minmax(0, 1fr)",
    height: "min(700px, 100dvh - 32PX)",
    "@media": {
      [phone]: { gridTemplateColumns: "minmax(0, 1fr)", height: "auto" },
      [short]: { height: "auto" },
    },
  },
]);

export const showcase = style([
  chamber,
  {
    "@media": {
      [phone]: {
        selectors: {
          "&::after": {
            top: "auto",
            bottom: 0,
            left: "4px",
            right: "4px",
            width: "auto",
            height: "1px",
            background: dividerTokens.cutX,
          },
        },
      },
    },
  },
]);
// The preview was a framed panel. Here the chamber itself is the frame.
globalStyle(`${showcase} > ${pools.portrait}`, {
  flex: 1,
  width: "100%",
  padding: "24px",
  borderRadius: 0,
  boxShadow: "none",
});
globalStyle(`${showcase} ${pools.fan}`, {
  width: "44%",
  maxWidth: "172px",
  margin: "20px auto 52px",
  "@media": {
    [phone]: { width: "92px", margin: "12px auto 30px" },
    [short]: { width: "96px", margin: "8px auto 30px" },
  },
});
globalStyle(`${showcase} ${pools.caption}`, {
  width: "100%",
  paddingBottom: 0,
});

export const controls = style([
  pane,
  {
    gap: "16px",
    "@media": { [phone]: { padding: "20px 22px 22px" } },
  },
]);

// Three serif tabs and a count are wider than the pane on a small phone's side.
globalStyle(`${controls} [role="tab"]`, {
  "@media": { [short]: { paddingInline: "4px", fontSize: t.type.lg } },
});

/** The title and code share a line, clear of the floating close button. */
export const head = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px 16px",
  minHeight: "50px",
  paddingInlineEnd: "44px",
  "@media": { [phone]: { paddingInlineEnd: 0 } },
});
export const title = style({
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
});

export const field = style({
  display: "grid",
  gap: "7px",
  minWidth: 0,
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
});

/** The open tab takes the height left between the tabs and the actions. */
export const panel = style({
  flex: "1 1 0",
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  minHeight: 0,
  // Room for the focus rings that scrolling would otherwise clip.
  margin: "-3px",
  padding: "3px",
  overflowY: "auto",
  color: t.ink.primary,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  "@media": {
    [phone]: { flex: "none", minHeight: "292px", overflowY: "visible" },
    [short]: { flex: "none", minHeight: "220px", overflowY: "visible" },
  },
});
globalStyle(`${panel} > ${pools.list}`, {
  flex: "1 1 0",
  height: "auto",
  minHeight: 0,
  "@media": {
    [phone]: { flex: "none", height: "228px" },
    [short]: { flex: "none", height: "180px" },
  },
});
globalStyle(`${panel} > ${pools.exceptions}`, {
  flex: "1 1 0",
  maxHeight: "none",
  minHeight: 0,
  "@media": {
    [phone]: { flex: "none" },
    [short]: { flex: "none" },
  },
});

/** Two short controls fit side by side on any phone. */
export const pair = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "12px",
});

export const dateInput = style({
  boxSizing: "border-box",
  width: "100%",
  minWidth: 0,
  height: t.size.control,
  padding: "0 14px",
  border: `1px solid ${t.color.fieldEdge}`,
  borderRadius: t.size.radius,
  background: t.color.field,
  color: t.ink.primary,
  colorScheme: "dark",
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  ":focus-visible": {
    outline: `${t.ring.line} solid ${t.color.focus}`,
    outlineOffset: t.ring.offset,
  },
});

export const rarities = style({
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gap: "8px",
  "@media": {
    "(max-width: 480px)": { gridTemplateColumns: "repeat(2, minmax(0, 1fr))" },
  },
});
export const rarity = style({
  appearance: "none",
  minHeight: t.size.compact,
  padding: "6px 8px",
  border: `1px solid ${t.color.edge}`,
  borderRadius: t.radius.md,
  background: t.glass.recessed,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.2 ${t.font.display}`,
  textTransform: "capitalize",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: `color ${settleTransition}, border-color ${settleTransition}, background-color ${settleTransition}`,
    },
  },
  selectors: {
    "&:hover": { borderColor: t.color.goldEdge, color: t.ink.primary },
    '&[aria-pressed="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
      color: t.ink.primary,
    },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});

export const actions = style({
  flexDirection: "row",
  flexWrap: "wrap",
  alignItems: "center",
  "@media": {
    [phone]: {
      position: "sticky",
      zIndex: 3,
      bottom: 0,
      marginBottom: "-22px",
      paddingBlock: "16px 22px",
      background: "inherit",
    },
  },
});
/** What still stands between this draft and saving it. */
export const status = style({
  flex: "1 1 auto",
  minWidth: 0,
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  textAlign: "end",
  overflowWrap: "anywhere",
});
export const save = style({ marginInlineStart: "auto" });
// Finish exceptions joins these two, and all three should hold one row.
globalStyle(`${actions} > button`, { paddingInline: t.space.md });
