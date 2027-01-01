import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as split,
} from "@spellwake/ui/tokens";
import * as builder from "../builder/builder.css";
import * as messages from "../messages/messages.css";
import * as prizes from "./prize-breakdown.css";

const { font, ink, glass, type, radius } = t;
const phone = "(max-width: 760px)";
const narrow = "(max-width: 1120px)";
const short = "(max-height: 710px) and (min-width: 761px)";
const row = { display: "flex", alignItems: "center", minWidth: 0 } as const;
const center = { ...row, justifyContent: "center" } as const;
const column = {
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  minHeight: 0,
} as const;
const truncate = {
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  minWidth: 0,
} as const;
const glow = "0 2px 18px " + split.showcaseBg;
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const number = { fontVariantNumeric: "tabular-nums" } as const;
// The hub fills a viewport. Keep its reference type sizes across desktop
// densities while preserving the reader's preferred font size.
const screen = (size: string) => `calc(${size} / var(--sw-display-scale, 1))`;

export const page = style({
  ...column,
  flex: 1,
  color: ink.primary,
  font: "500 " + screen(type.sm) + "/1.3 " + font.face,
  overflow: "auto",
  padding: "0 3.3% 3.5%",
  gap: "12px",
  "@media": {
    [narrow]: { padding: "0 2.5% 2%" },
    [phone]: { padding: "0 4% 24px" },
  },
});
export const header = style({
  ...row,
  gap: "24px",
  minHeight: "clamp(92PX, 12.5vh, 114PX)",
  textShadow: glow,
  "@media": {
    [narrow]: { gap: "16px", minHeight: "96px" },
    [short]: { minHeight: "84px" },
    [phone]: { minHeight: "84PX", gap: "8px" },
  },
});
const markSize = style({
  height: "54px",
  alignSelf: "center",
  "@media": { [phone]: { display: "none" } },
});
export const mark = style([markSize, { width: "43px" }]);
export const markDivider = markSize;
export const identity = style({ ...column, flex: 1, gap: "4px" });
export const title = style({
  ...truncate,
  margin: 0,
  font: "500 " + screen(type.hero) + "/1.26 " + font.display,
  letterSpacing: "-.02em",
  "@media": {
    [narrow]: { fontSize: screen(type.display) },
    [phone]: { fontSize: screen(type.lg) },
  },
});
export const subtitle = style({
  ...truncate,
  color: ink.secondary,
  "@media": { [phone]: { fontSize: screen(type.xs) } },
});
/** One shell: your round in the dark chamber, the event in the lighter pane. */
export const layout = style({
  position: "relative",
  isolation: "isolate",
  overflow: "hidden",
  borderRadius: split.shellRadius,
  border: "1px solid " + split.shellBorder,
  backgroundColor: split.shellBg,
  boxShadow: t.shadow.panel,
  display: "grid",
  flex: 1,
  gridTemplateColumns: "minmax(0,1fr) minmax(415px,39%)",
  gridTemplateRows: "minmax(0,1fr)",
  minHeight: "552px",
  "@media": {
    [narrow]: {
      gridTemplateColumns: "minmax(0,1fr) minmax(365px,42%)",
    },
    [short]: { minHeight: "440px" },
    [phone]: {
      flex: "none",
      minHeight: 0,
      gridTemplateColumns: "minmax(0,1fr)",
      gridTemplateRows: "auto",
    },
  },
});
export const arena = style({
  ...column,
  position: "relative",
  isolation: "isolate",
  alignItems: "center",
  textShadow: glow,
  justifyContent: "space-between",
  padding: "28px 5% 18px",
  overflow: "hidden",
  background: split.showcaseFallbackBg,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      zIndex: 4,
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [short]: { padding: "14px 4% 8px" },
    [phone]: {
      minHeight: "min(55dvh,455PX)",
      gap: "18PX",
      padding: "22PX 5% 14PX",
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
});
export const arenaGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 16%",
  background: `radial-gradient(ellipse 56% 50% at 50% 46%, ${tint(ink.gold, 15)}, ${tint(ink.gold, 4)} 52%, transparent)`,
  pointerEvents: "none",
});
globalStyle(arena + " > :not([aria-hidden])", {
  position: "relative",
  zIndex: 2,
});
export const stage = style({
  ...column,
  alignItems: "center",
  justifyContent: "center",
  flex: 1,
  width: "100%",
  textAlign: "center",
});
export const headline = style({
  color: ink.primary,
  font: "500 calc(" + screen(type.hero) + " * 1.4)/1.16 " + font.display,
  margin: 0,
  letterSpacing: "-.025em",
  textWrap: "balance",
  "@media": {
    [narrow]: { fontSize: screen(type.hero) },
    [short]: { fontSize: screen(type.hero) },
  },
});
export const round = style({
  ...number,
  margin: "8px 0 34px",
  color: ink.secondary,
  font: "400 " + screen(type.md) + "/1.4 " + font.face,
  "@media": {
    [narrow]: { fontSize: screen(type.sm), marginBottom: "24px" },
    [short]: { margin: "4px 0 12px", fontSize: screen(type.sm) },
    [phone]: { margin: "4PX 0 18PX" },
  },
});
export const duel = style({
  display: "grid",
  gridTemplateColumns: "repeat(2,minmax(0,1fr))",
  width: "100%",
  maxWidth: "620PX",
  columnGap: "12%",
  alignItems: "start",
});
export const pod = style({
  display: "grid",
  gridTemplateColumns: "repeat(2,minmax(0,1fr))",
  gap: "10px",
  width: "100%",
  maxWidth: "620px",
});
export const seat = style({
  ...column,
  alignItems: "center",
  gap: "6px",
  position: "relative",
  maxWidth: "100%",
  vars: { "--hub-seal": "min(17.6vw,26vh,232PX)" },
  "@media": {
    [narrow]: { vars: { "--hub-seal": "min(17vw,23vh,170PX)" } },
    [phone]: { vars: { "--hub-seal": "min(34vw,158PX)" } },
  },
});
globalStyle(pod + " " + seat, {
  vars: { "--hub-seal": "min(12vw,13vh,128px)" },
  "@media": { [phone]: { vars: { "--hub-seal": "min(25vw,100px)" } } },
});
globalStyle(seat + " [data-seal]", {
  width: "var(--hub-seal)",
  height: "var(--hub-seal)",
});
export const vs = style({
  ...center,
  ...number,
  position: "absolute",
  left: "100%",
  top: 0,
  width: "27.27%",
  height: "var(--hub-seal)",
  color: ink.secondary,
  font: "500 " + screen(type.display) + " " + font.display,
  whiteSpace: "nowrap",
  "@media": { [narrow]: { fontSize: screen(type.xl) } },
});
export const name = style({
  ...truncate,
  maxWidth: "100%",
  font: "500 " + screen(type.xl) + "/1.3 " + font.display,
  letterSpacing: "-.01em",
  "@media": { [narrow]: { fontSize: screen(type.lg) } },
});
globalStyle(pod + " " + name, { fontSize: type.lg });
export const record = style({
  ...number,
  fontSize: screen(type.sm),
  color: ink.secondary,
  "@media": { [phone]: { fontSize: screen(type.xs) } },
});
export const you = style({ color: ink.goldBright });
export const action = style({
  ...center,
  marginTop: "30PX",
  minHeight: "48PX",
  "@media": {
    [short]: { marginTop: "14px" },
    [phone]: { marginTop: "22PX" },
  },
});
export const join = style({
  selectors: {
    "&&": { minWidth: "184PX", minHeight: "48PX", fontSize: screen(type.md) },
  },
});
export const tools = style([dividerTop, {
  ...center,
  width: "100%",
  flexWrap: "wrap",
  maxWidth: "100%",
  gap: "10px 22PX",
  paddingTop: "16px",
  "@media": {
    [phone]: { gap: "6px 12px", paddingTop: "12PX" },
    [short]: { paddingTop: "8px" },
  },
}]);
export const tool = style({
  ...center,
  gap: "7px",
  color: ink.primary,
  textShadow: "inherit",
  font: "600 " + screen(type.sm) + "/1.3 " + font.face,
  background: "transparent",
  border: "none",
  borderRadius: radius.sm,
  padding: "0 4px",
  cursor: "pointer",
  minHeight: "44PX",
  whiteSpace: "nowrap",
  ":hover": { color: ink.goldBright },
  ":disabled": { opacity: 0.35, cursor: "default" },
  ":focus-visible": {
    outline: "2px solid " + t.color.focus,
    outlineOffset: "2px",
  },
  "@media": { [narrow]: { fontSize: screen(type.xs) } },
});
globalStyle(tools + " button + button", {
  position: "relative",
  paddingLeft: "22PX",
  borderRadius: 0,
  "@media": { [narrow]: { paddingLeft: "10px" } },
});
globalStyle(tools + " button + button::before", {
  content: '""',
  position: "absolute",
  top: "6px",
  bottom: "6px",
  left: 0,
  width: "1px",
  background: dividerTokens.cutY,
  pointerEvents: "none",
});
// On small screens give the registered deck a row above Edit Deck and Prizes.
globalStyle(tools + " > button:first-child:nth-last-child(3)", {
  "@media": { "(max-width: 460px)": { flexBasis: "100%" } },
});
globalStyle(tools + " > button:nth-child(2):nth-last-child(2)", {
  "@media": {
    "(max-width: 460px)": { paddingLeft: "4px" },
  },
});
globalStyle(tools + " > button:nth-child(2):nth-last-child(2)::before", {
  "@media": {
    "(max-width: 460px)": { display: "none" },
  },
});
export const box = style({
  width: "104px",
  height: "104px",
  margin: "-24px -7px -14px -12px",
  objectFit: "contain",
  pointerEvents: "none",
  "@media": {
    [narrow]: {
      width: "80px",
      height: "80px",
      margin: "-16px -6px -10px -9px",
    },
  },
});
export const deckLabel = style({
  ...column,
  gap: "3px",
  textAlign: "left",
  maxWidth: "min(21vw,260px)",
  "@media": { [phone]: { maxWidth: "38vw" } },
});
export const deckName = style({
  ...truncate,
  font: "500 " + screen(type.md) + "/1.25 " + font.display,
  "@media": { [narrow]: { fontSize: screen(type.sm) } },
});
export const view = style({
  ...row,
  gap: "5px",
  fontSize: screen(type.xs),
  color: ink.secondary,
});

export const board = style({
  ...column,
  background: split.controlsBg,
  overflow: "hidden",
  "@media": { [phone]: { height: "clamp(536PX,68dvh,660PX)" } },
});
export const tabs = style({
  flexShrink: 0,
  paddingInline: "5%",
});
globalStyle(tabs + " [role=tab]", {
  padding: "0.72em 0",
  fontSize: screen(type.xl),
  lineHeight: 1.3,
  "@media": {
    [narrow]: { fontSize: screen(type.lg), paddingBlock: "0.82em" },
  },
});
// Keep chat aligned with the standings, scoped to this board only.
globalStyle(board + " ." + messages.body, {
  vars: { "--chat-avatar-size": "32PX" },
  padding: "1.25em 5% 0.5em",
  justifyContent: "safe flex-end",
});
globalStyle(board + " ." + messages.day, {
  fontSize: screen(type.xs),
  marginBottom: "1.25em",
});
globalStyle(board + " ." + messages.message + ":not([data-grouped])", {
  marginBottom: "0.9em",
});
globalStyle(board + " ." + messages.body + " [data-seal]", {
  width: "var(--chat-avatar-size)",
  height: "var(--chat-avatar-size)",
});
globalStyle(board + " ." + messages.bubble, {
  fontSize: screen(type.sm),
  padding: "0.65em 1em",
});
globalStyle(board + " ." + messages.composerWrap, {
  padding: "0.75em 5% 1.25em",
});
globalStyle(board + " ." + messages.composer, {
  padding: "6PX 6PX 6PX 1em",
});
globalStyle(board + " ." + messages.textarea, {
  fontSize: screen(type.md),
  lineHeight: 1.4,
  paddingBlock: "0.4em",
});
globalStyle(board + " ." + messages.sendButton, {
  width: "36PX",
  height: "36PX",
});
export const rows = style({
  ...column,
  flex: 1,
  overflowY: "auto",
  scrollbarWidth: "thin",
  ...number,
});
const grid = style([
  dividerBottom,
  {
    display: "grid",
    gridTemplateColumns: "21PX minmax(0,1fr) 58PX",
    alignItems: "center",
    gap: "10PX",
    padding: "6PX 5%",
    textAlign: "right",
    selectors: {
      '&[data-ties="true"]': {
        gridTemplateColumns: "21PX minmax(0,1fr) 58PX 56PX",
      },
    },
    "@media": {
      [narrow]: {
        gridTemplateColumns: "14PX minmax(0,1fr) 50PX",
        padding: "5PX 4%",
        gap: "8PX",
        selectors: {
          '&[data-ties="true"]': {
            gridTemplateColumns: "14PX minmax(0,1fr) 52PX 52PX",
          },
        },
      },
    },
  },
]);
globalStyle(grid + " > :nth-child(-n+2)", { textAlign: "left" });
export const columns = style([
  grid,
  { fontSize: screen(type.xs), minHeight: "40PX", color: ink.muted },
]);
export const tiebreak = style({
  background: "none",
  border: 0,
  padding: 0,
  color: "inherit",
  font: "inherit",
  textAlign: "right",
  cursor: "help",
  ":hover": { color: ink.primary },
});
export const standing = style([
  grid,
  {
    flex: "1 0 auto",
    minHeight: "54PX",
    maxHeight: "98PX",
    "@media": { [narrow]: { minHeight: "47PX" } },
  },
]);
// The footer draws its own line under the last row.
globalStyle(standing + ":last-child::after", { display: "none" });
export const person = style({
  ...row,
  gap: "11PX",
  "@media": { [narrow]: { gap: "8PX" } },
});
globalStyle(person + " [data-seal]", {
  width: "clamp(31PX,3.15vw,39PX)",
  height: "clamp(31PX,3.15vw,39PX)",
});
export const player = style({
  ...truncate,
  flex: 1,
  font: "500 " + screen(type.lg) + "/1.3 " + font.display,
  letterSpacing: "-.015em",
  "@media": { [narrow]: { fontSize: screen(type.sm) } },
});
export const quiet = style({ fontSize: screen(type.xs), color: ink.muted });
export const footer = style([
  dividerTop,
  {
    ...row,
    ...number,
    justifyContent: "space-between",
    padding: "4PX 5%",
    color: ink.secondary,
    fontSize: screen(type.xs),
    "@media": { [narrow]: { paddingInline: "4%" } },
  },
]);
globalStyle(footer + " button", { color: ink.goldBright });
export const roundNav = style([
  dividerBottom,
  {
    ...row,
    justifyContent: "space-between",
    padding: "10px 4%",
  },
]);
export const steps = style({
  ...row,
  gap: "7px",
  marginLeft: "auto",
  fontSize: screen(type.sm),
});
const pairGrid = style([
  dividerBottom,
  {
    display: "grid",
    alignItems: "center",
    gridTemplateColumns: "44PX minmax(0, 1fr) 24%",
    gap: "4%",
    paddingInline: "5%",
    "@media": {
      [narrow]: {
        gridTemplateColumns: "34PX minmax(0, 1fr) 25%",
        gap: "3%",
        paddingInline: "4%",
      },
    },
  },
]);
globalStyle(pairGrid + " > :first-child", { textAlign: "center" });
globalStyle(pairGrid + " > :last-child", { textAlign: "right" });
export const pairColumns = style([pairGrid, quiet, { minHeight: "40PX" }]);
export const pairing = style([
  pairGrid,
  {
    flex: "1 0 auto",
    paddingBlock: "14PX",
    selectors: { '&[data-pod="false"]': { maxHeight: "166PX" } },
  },
]);
export const tableNumber = style({
  font: "500 " + screen(type.xl) + "/1.2 " + font.display,
});
export const seats = style({ ...column, gap: "10PX" });
globalStyle(seats + ' [data-winner="true"]', { color: ink.goldBright });
export const pairStatus = style({
  ...column,
  gap: "4PX",
  overflowWrap: "anywhere",
  color: ink.secondary,
  selectors: { '&[data-playing="true"]': { color: t.status.successInk } },
  "@media": { [narrow]: { fontSize: screen(type.xs) } },
});
export const score = style({ fontSize: screen(type.lg), color: ink.primary });
globalStyle(standing + '[data-self="true"],' + pairing + '[data-self="true"]', {
  background: t.chrome.selected,
  color: ink.goldBright,
});
// Show the payout list on the same frame as the native modal backdrop.
export const prizeDialog = style({
  selectors: { '&[data-presentation="dialog"]': { transition: "none" } },
});
/** The payout list, as one ledger. */
export const prizeRows = style({
  ...column,
  padding: "2px 16px",
  borderRadius: radius.lg,
  border: "1px solid " + split.paneDivider,
  backgroundColor: glass.recessed,
});
globalStyle(prizeRows + " ." + prizes.prizeList, { gap: 0 });
globalStyle(prizeRows + " ." + prizes.prizeRow, {
  position: "relative",
  minHeight: "52px",
  padding: "9px 0",
  border: 0,
  borderRadius: 0,
  backgroundColor: "transparent",
  fontSize: type.md,
});
globalStyle(
  prizeRows + " ." + prizes.prizeRow + " + ." + prizes.prizeRow + "::before",
  {
    content: '""',
    position: "absolute",
    top: 0,
    left: 0,
    right: 0,
    height: "1px",
    background: dividerTokens.cutX,
    pointerEvents: "none",
  },
);
export const prize = style({
  minWidth: 0,
  marginLeft: "auto",
  textAlign: "right",
  overflowWrap: "anywhere",
});
export const deckDialog = style({
  selectors: { '&[data-presentation="dialog"]': { width: "min(640PX,96vw)" } },
});
globalStyle(deckDialog + " [data-dialog-body]", { padding: 0 });
// Give both pickers room for "Mana value", including when sorting by mana.
const stackControls = "deck (inline-size < 40rem)";
globalStyle(deckDialog + " ." + builder.sortBox, {
  flex: "0 1 14rem",
  minWidth: 0,
  "@container": { [stackControls]: { flex: "1 1 0" } },
});
globalStyle(deckDialog + " ." + builder.viewToggle, {
  "@container": {
    [stackControls]: {
      flexBasis: "100%",
      display: "flex",
      justifyContent: "center",
    },
  },
});
globalStyle(deckDialog + " [data-segment-label]", { display: "inline" });
globalStyle(deckDialog + ' [role="radiogroup"][data-size] label', {
  "@container": { [stackControls]: { paddingInline: t.space.md } },
});
export const deckBody = style({ ...column, height: "min(72dvh,800PX)" });
export const deckTabPane = style([
  column,
  {
    flex: 1,
    selectors: {
      "&&": {
        border: 0,
        borderRadius: 0,
        boxShadow: "none",
        backdropFilter: "none",
        WebkitBackdropFilter: "none",
        background: "transparent",
      },
    },
  },
]);
