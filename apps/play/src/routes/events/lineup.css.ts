import { globalStyle, style } from "@vanilla-extract/css";
import { standardMotion } from "@spellwake/ui/motion";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

const { ink, font, glass, shadow, radius, chrome } = t;
// Match the 1440-wide lineup with the app's desktop density. These sizes
// still scale with the shell, reader preferences and the compact breakpoints.
const type = {
  xs: t.type.md,
  sm: t.type.lg,
  md: t.type.xl,
  lg: t.type.xl,
  xl: t.type.display,
  display: t.type.hero,
};
const row = { display: "flex", alignItems: "center", gap: "12px" } as const;
const column = {
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
} as const;
const centered = { ...row, justifyContent: "center" } as const;
const truncate = {
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  minWidth: 0,
} as const;
/** Everything that floats over the table: opaque obsidian, lit like the dialogs. */
const surface = {
  background: stage.controlsBg,
  border: "1px solid " + stage.shellBorder,
  borderRadius: stage.shellRadius,
  boxShadow: shadow.panel,
} as const;
const touch = {
  ...centered,
  padding: 0,
  margin: 0,
  background: "transparent",
  border: 0,
  color: "inherit",
  font: "inherit",
  cursor: "pointer",
  borderRadius: radius.md,
} as const;
const heading = "500 " + type.xl + "/1.25 " + font.display;
const sub = "500 " + type.sm + "/1.35 " + font.face;
const narrow = "screen and (max-width: 1120px)";
const small = "screen and (max-width: 760px)";
const short = "screen and (max-height: 680px)";
/** An upright tablet. The title would vanish beside every control in one row. */
const upright =
  "screen and (min-width: 761px) and (max-width: 900px) and (min-height: 471px)";
/** A phone on its side: one header row, the seats, then the deck beside the tools. */
const sideways = "screen and (max-width: 960px) and (max-height: 470px)";
const glow = "0 3px 8px " + ink.inverse + ",0 5px 23px " + glass.elevated;

export const page = style({
  position: "relative",
  flex: 1,
  width: "100%",
  height: "100%",
  minHeight: 0,
  isolation: "isolate",
  overflow: "hidden",
  color: ink.primary,
  font: "500 " + t.type.lg + "/1.35 " + font.face,
  "@media": {
    [small]: {
      display: "flex",
      flexDirection: "column",
      overflowY: "auto",
      paddingBottom: "21px",
      gap: "18px",
    },
    [sideways]: {
      display: "grid",
      gridTemplateColumns: "minmax(0, 1fr) auto",
      gridTemplateRows: "auto minmax(0, 1fr) auto auto",
      overflow: "hidden",
      padding: "0 0 12px",
      gap: 0,
    },
  },
});
globalStyle(page + " button:focus-visible", {
  outline: "3px solid " + t.color.focus,
  outlineOffset: "3px",
});
globalStyle(page + " button:disabled", { cursor: "default" });
export const header = style({
  ...row,
  position: "relative",
  padding: "0 51px",
  height: "124px",
  gap: "32px",
  zIndex: 2,
  textShadow: glow,
  "@media": {
    [narrow]: { padding: "0 26px", gap: "18px", height: "101px" },
    [upright]: {
      padding: "18px 26px 0",
      gap: "8px 18px",
      height: "auto",
      flexWrap: "wrap",
    },
    [small]: {
      padding: "18px 16px 0",
      gap: "10px 16px",
      height: "auto",
      flexWrap: "wrap",
    },
    [sideways]: {
      gridColumn: "1 / -1",
      padding: "0 18px",
      gap: "10px",
      height: "66px",
      flexWrap: "nowrap",
    },
  },
});
export const back = style({
  ...touch,
  fontSize: t.type.xl,
  fontWeight: 600,
  minHeight: "57px",
  textShadow: glow,
  flexShrink: 0,
  ":hover": { color: ink.goldBright },
  "@media": { [sideways]: { fontSize: t.type.lg } },
});
export const divider = style({
  height: "34px",
  width: "1px",
  background: dividerTokens.cutY,
  flexShrink: 0,
  "@media": { [small]: { display: "none" } },
});
export const titleGroup = style({
  ...column,
  gap: "4px",
  "@media": { [small]: { flex: 1 }, [upright]: { flex: 1 } },
});
export const titleRow = style({ ...row });
globalStyle(titleRow + " h1", {
  ...truncate,
  font: "500 " + type.display + "/1.14 " + font.display,
  margin: 0,
  "@media": {
    [small]: { fontSize: type.lg },
    [sideways]: { fontSize: type.lg },
  },
});
export const subtitle = style({
  ...truncate,
  font: sub,
  color: ink.secondary,
  "@media": { [sideways]: { fontSize: t.type.sm } },
});
export const count = style({
  ...row,
  whiteSpace: "nowrap",
  font: sub,
  color: ink.secondary,
  fontVariantNumeric: "tabular-nums",
});
export const controls = style({
  ...row,
  marginLeft: "auto",
  gap: "28px",
  flexShrink: 0,
  "@media": {
    [narrow]: { gap: "16px" },
    [upright]: { width: "100%", justifyContent: "flex-end" },
    [small]: {
      width: "100%",
      gap: "8px",
      flexWrap: "wrap",
      justifyContent: "space-between",
      fontSize: type.sm,
    },
    [sideways]: {
      width: "auto",
      gap: "9px",
      flexWrap: "nowrap",
    },
  },
});
export const accessSplit = style({
  display: "inline-flex",
  alignItems: "center",
  height: "44px",
  borderRadius: radius.pill,
  border: "1px solid " + stage.shellBorder,
  background: stage.controlsBg,
  overflow: "hidden",
  flexShrink: 0,
});
export const accessSplitPart = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  color: ink.primary,
  font: "500 " + t.type.md + "/1 " + font.face,
  height: "100%",
  paddingInline: "15px",
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  cursor: "pointer",
  whiteSpace: "nowrap",
  transition: "background-color 140ms ease, color 140ms ease",
  "@media": {
    [small]: { paddingInline: "8px" },
    [sideways]: { paddingInline: "11px" },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      background: chrome.selected,
      color: ink.goldBright,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
  },
});
export const accessSplitLabel = style({
  color: ink.secondary,
  font: "500 " + t.type.md + "/1 " + font.face,
  height: "100%",
  paddingInline: "15px",
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  whiteSpace: "nowrap",
  cursor: "default",
});
export const accessSplitSeam = style({
  width: "1px",
  height: "20px",
  background: dividerTokens.cutY,
  flexShrink: 0,
});
export const visibilityLabel = style({
  display: "inline-grid",
  placeItems: "center",
});
export const visibilityText = style({
  gridArea: "1 / 1",
  selectors: {
    '&[data-hidden="true"]': {
      visibility: "hidden",
    },
  },
});
export const utilities = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  paddingLeft: "26px",
  flexShrink: 0,
  selectors: {
    "&::before": {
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
  },
  "@media": {
    [narrow]: { paddingLeft: "18px" },
    [small]: {
      paddingLeft: 0,
      marginLeft: "auto",
      selectors: { "&::before": { display: "none" } },
    },
    [sideways]: { paddingLeft: "12px" },
  },
});
globalStyle(utilities + " > div", {
  marginLeft: 0,
});
export const timer = style({
  selectors: {
    "&&": {
      background: "transparent",
      border: 0,
      boxShadow: "none",
      padding: 0,
      backdropFilter: "none",
      font: sub,
    },
  },
  "@media": {
    [small]: { selectors: { "&&": { fontSize: t.type.sm } } },
    [sideways]: { selectors: { "&&": { fontSize: t.type.sm } } },
  },
});
export const privacy = style({
  ...touch,
  minHeight: "54px",
  fontSize: t.type.xl,
  fontWeight: 600,
  textShadow: glow,
  ":hover": { color: ink.goldBright },
});
globalStyle(controls + " span." + privacy, { cursor: "default" });

export const lineup = style({
  position: "absolute",
  inset: 0,
  display: "flex",
  justifyContent: "center",
  alignItems: "center",
  padding: "0 2% 3.75%",
  vars: { "--diameter": "187px", "--seat-width": "276px" },
  selectors: {
    "&[data-small=true]": { vars: { "--seat-width": "347px" } },
    "&[data-dense=true]": {
      vars: { "--diameter": "176px", "--seat-width": "218px" },
    },
    "&[data-large=true]": {
      paddingBottom: 0,
      paddingTop: "2%",
      vars: { "--diameter": "132px", "--seat-width": "207px" },
    },
  },
  "@media": {
    [small]: {
      position: "relative",
      padding: "8px 16px",
      flexDirection: "column",
      flex: "1 0 auto",
      gap: "21px",
      // The seats' soft shadows reach past the page and must not widen it.
      overflowX: "clip",
    },
    [sideways]: {
      gridColumn: "1 / -1",
      position: "relative",
      flexDirection: "column",
      justifyContent: "safe center",
      padding: "4px 20px 10px",
      gap: "10px",
      minHeight: 0,
      overflowY: "auto",
      overscrollBehavior: "contain",
      selectors: {
        "&[data-dense=true]": { paddingInline: "12px" },
        "&[data-large=true]": { paddingBlock: "4px 10px" },
      },
    },
  },
});
export const players = style({
  ...centered,
  gap: 0,
  width: "100%",
  minWidth: 0,
  selectors: {
    [`${lineup}[data-large=true] &`]: {
      display: "grid",
      maxWidth: "calc(var(--seat-width) * 8)",
      gridTemplateColumns: "repeat(8,minmax(0,1fr))",
      rowGap: "44px",
    },
  },
  "@media": {
    [short]: {
      selectors: { [`${lineup}[data-large=true] &`]: { rowGap: "8px" } },
    },
    [small]: {
      display: "grid",
      gridTemplateColumns: "repeat(2,minmax(0,1fr))",
      rowGap: "23px",
      selectors: {
        [`${lineup}[data-large=true] &`]: {
          gridTemplateColumns: "repeat(auto-fit,minmax(181px,1fr))",
          rowGap: "21px",
        },
      },
    },
    [sideways]: {
      display: "flex",
      selectors: {
        [`${lineup}[data-large=true] &`]: {
          gridTemplateColumns: "repeat(8,minmax(0,1fr))",
          rowGap: "16px",
        },
      },
    },
  },
});
const seatContent = {
  ...column,
  alignItems: "center",
  textAlign: "center",
  textShadow: glow,
} as const;
export const person = style({
  ...seatContent,
  position: "relative",
  isolation: "isolate",
  flex: "0 1 var(--seat-width)",
  minWidth: 0,
  containerType: "inline-size",
  "::before": {
    content: '""',
    position: "absolute",
    inset: "-12% -28% -19%",
    pointerEvents: "none",
    zIndex: -1,
    background:
      "radial-gradient(ellipse closest-side," +
      glass.elevated +
      "," +
      glass.recessed +
      " 48%,transparent)",
  },
});
export const seatButton = style({
  ...touch,
  ...seatContent,
  width: "100%",
  gap: 0,
  position: "relative",
  borderRadius: radius.lg,
});
export const seal = style({
  display: "grid",
  placeItems: "center",
  width: "min(var(--diameter), 89cqw)",
  aspectRatio: "1",
  position: "relative",
  filter: "drop-shadow(0 10px 12px " + glass.recessed + ")",
  selectors: { "&[data-basic=true]": { filter: "brightness(1.56)" } },
  "@media": {
    [short]: {
      maxWidth: "16vh",
      selectors: { [`${lineup}[data-large=true] &`]: { maxWidth: "10vh" } },
    },
    [small]: { maxWidth: "130px" },
    [sideways]: {
      maxWidth: "104px",
      selectors: {
        [`${lineup}[data-dense=true] &`]: { maxWidth: "88px" },
        [`${lineup}[data-large=true] &`]: { maxWidth: "76px" },
      },
    },
  },
});
globalStyle(seal + " > span:has([data-seal])", {
  position: "absolute",
  left: "50%",
  top: "50%",
  transform: "translate(-50%, -50%)",
  width: "100%",
  height: "100%",
});
globalStyle(seal + " [data-seal]", { maxWidth: "100%", maxHeight: "100%" });
export const emptySeal = style({
  ...centered,
  width: "70%",
  height: "70%",
  borderRadius: radius.pill,
  border: "1px dashed " + ink.muted,
  background: glass.recessed,
  color: ink.secondary,
  selectors: {
    [`${seatButton}:hover &`]: {
      color: ink.goldBright,
      borderColor: ink.gold,
      background: glass.control,
    },
  },
});
export const host = style({ color: ink.gold, flexShrink: 0 });
export const name = style({
  ...centered,
  maxWidth: "calc(100% - 10px)",
  font: heading,
  gap: "6px",
  marginTop: "1px",
  whiteSpace: "nowrap",
  selectors: {
    [`${lineup}[data-dense=true] &`]: { fontSize: type.xl },
    [`${lineup}[data-large=true] ${person}[data-self=true] &`]: {
      color: ink.goldBright,
    },
    [`${person}[data-found=true] &`]: {
      color: ink.goldBright,
      textDecoration: "underline",
      textUnderlineOffset: "5px",
    },
    [`${seatButton}:hover &`]: { color: ink.goldBright },
  },
  "@media": {
    [narrow]: { fontSize: type.lg },
    [small]: {
      fontSize: type.md,
      selectors: { [`${lineup}[data-dense=true] &`]: { fontSize: t.type.lg } },
    },
    [sideways]: {
      fontSize: t.type.lg,
      selectors: { [`${lineup}[data-dense=true] &`]: { fontSize: t.type.sm } },
    },
  },
});
globalStyle(name + " > span:last-child", truncate);
export const teamChoice = style({
  marginTop: "10px",
  maxWidth: "96%",
});
export const teamHint = style({
  position: "absolute",
  top: "18%",
  width: "90%",
  textAlign: "center",
  color: ink.secondary,
  font: sub,
  selectors: { "&[data-warning=true]": { color: ink.gold } },
});

export const role = style({
  font: sub,
  color: ink.gold,
  marginTop: "4px",
  "@container": { "(max-width: 170px)": { fontSize: type.xs } },
});

export const status = style({
  ...centered,
  color: ink.secondary,
  marginTop: "6px",
  minHeight: "26px",
  font: sub,
  gap: "5px",
  whiteSpace: "nowrap",
  selectors: {
    [`${role} + &`]: { marginTop: 0, fontSize: type.sm },
    "&[data-warning=true]": { color: t.status.warningInk },
  },
  "@media": {
    [narrow]: { fontSize: type.xs },
    [sideways]: {
      selectors: {
        [`${lineup}[data-dense=true] &`]: { fontSize: t.type.xs, gap: "3px" },
      },
    },
  },
});
globalStyle(status + " svg", { color: t.status.successInk });
export const loan = style({
  ...truncate,
  position: "absolute",
  maxWidth: "100%",
  top: "calc(100% + 6px)",
  color: ink.goldBright,
  fontSize: type.xs,
});
export const ellipsis = style({
  ...touch,
  position: "absolute",
  width: "41px",
  height: "41px",
  top: "min(calc(var(--diameter) * .5 - 21px),calc(44cqw - 21px))",
  right: "max(0px,calc(50% - var(--diameter) * .6))",
  // The portrait stops growing here, so its menu follows the portrait's edge.
  "@media": {
    [small]: { top: "44px", right: "max(0px,calc(50% - 106px))" },
    [sideways]: { top: "31px", right: "max(0px,calc(50% - 93px))" },
  },
  borderRadius: radius.pill,
  color: ink.secondary,
  ":hover": { background: chrome.hover, color: ink.primary },
  selectors: {
    [`${seatButton}[data-state=open] &`]: {
      background: chrome.hover,
      color: ink.primary,
    },
  },
});
export const teams = style({
  ...centered,
  width: "100%",
  minWidth: 0,
  gap: "36px",
  "@media": { [small]: { flexDirection: "column" } },
});
export const team = style({
  ...column,
  flex: "1 1 0",
  minWidth: 0,
  alignItems: "center",
  gap: "18px",
});
export const teamHeader = style({
  ...centered,
  maxWidth: "100%",
  whiteSpace: "nowrap",
  textShadow: glow,
  minHeight: "57px",
});
export const navigator = style({
  ...centered,
  position: "absolute",
  top: "24%",
  left: "50%",
  transform: "translateX(-50%)",
  gap: "19px",
  textShadow: glow,
  zIndex: 3,
  whiteSpace: "nowrap",
  font: heading,
  margin: 0,
  selectors: { [`${lineup}[data-large=true] &`]: { top: "19%" } },
  "@media": {
    [short]: {
      selectors: { [`${lineup}[data-large=true] &`]: { top: "13%" } },
    },
    [small]: {
      position: "relative",
      transform: "none",
      left: 0,
      flexWrap: "wrap",
      gap: "6px",
      // Here it stands in the flow above the seats instead of over them.
      top: 0,
      selectors: { [`${lineup}[data-large=true] &`]: { top: 0 } },
    },
    [sideways]: {
      position: "relative",
      top: 0,
      left: 0,
      transform: "none",
      selectors: { [`${lineup}[data-large=true] &`]: { top: 0 } },
    },
  },
});
export const stepper = style({
  ...centered,
  ...surface,
  borderRadius: radius.pill,
  padding: "4px",
  gap: 0,
  position: "relative",
});
globalStyle(stepper + " > button", {
  ...touch,
  minWidth: "56px",
  height: "56px",
  borderRadius: radius.pill,
  "@media": { [sideways]: { minWidth: "49px", height: "49px" } },
});
globalStyle(stepper + " > button[aria-expanded]", {
  width: "222px",
  flexShrink: 0,
  whiteSpace: "nowrap",
  fontVariantNumeric: "tabular-nums",
});
export const ranges = style({
  ...surface,
  position: "absolute",
  top: "80px",
  left: "50%",
  transform: "translateX(-50%)",
  display: "grid",
  gridTemplateColumns: "repeat(4,minmax(0,1fr))",
  width: "min(630px,90vw)",
  padding: "13px",
  gap: "6px",
  boxShadow: stage.shellShadow,
  maxHeight: "50vh",
  overflowY: "auto",
  "@media": {
    [small]: { gridTemplateColumns: "repeat(2,minmax(0,1fr))" },
  },
});
globalStyle(ranges + " button", {
  ...touch,
  ...column,
  padding: "16px 0",
  gap: "5px",
  font: "600 " + type.md + "/1.2 " + font.face,
});
globalStyle(ranges + " button[aria-current=true]", {
  background: chrome.selected,
  color: ink.goldBright,
});
globalStyle(ranges + " button:hover", { background: chrome.hover });
globalStyle(ranges + " small", { fontSize: type.xs, color: ink.secondary });

/** The player's own deck or packs in a dark chamber, with Ready beside it. */
export const dock = style({
  ...surface,
  display: "flex",
  alignItems: "stretch",
  position: "absolute",
  bottom: "60px",
  left: "50%",
  transform: "translateX(-50%)",
  height: "108px",
  maxWidth: "calc(100% - 41px)",
  "@media": {
    [narrow]: { bottom: "28px" },
    [small]: {
      // Ready, Chat and Rules stay in reach while the seats scroll behind them.
      position: "sticky",
      zIndex: 3,
      flexDirection: "column",
      transform: "none",
      left: 0,
      bottom: "82px",
      height: "auto",
      margin: "0 21px",
      maxWidth: "none",
    },
    [sideways]: {
      gridRow: 4,
      position: "relative",
      flexDirection: "row",
      transform: "none",
      left: 0,
      bottom: 0,
      height: "78px",
      margin: "0 0 0 20px",
      maxWidth: "none",
    },
  },
});
export const chamber = style({
  position: "relative",
  flex: "1 1 auto",
  minWidth: 0,
  display: "flex",
  alignItems: "center",
  gap: "14px",
  padding: "0 32px 0 28px",
  borderRadius: "inherit",
  background: stage.showcaseFallbackBg,
  selectors: {
    "&:not(:only-child)": { borderStartEndRadius: 0, borderEndEndRadius: 0 },
    "&:not(:only-child)::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [narrow]: { paddingInline: "20px 22px" },
    [small]: {
      flex: "none",
      justifyContent: "center",
      minHeight: "88px",
      padding: "12px 18px",
      selectors: {
        "&:not(:only-child)": {
          borderRadius: "inherit",
          borderEndStartRadius: 0,
          borderEndEndRadius: 0,
        },
        "&:not(:only-child)::after": {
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
    [sideways]: {
      flex: "1 1 auto",
      justifyContent: "flex-start",
      minHeight: 0,
      padding: "0 16px",
      selectors: {
        "&:not(:only-child)": {
          borderRadius: "inherit",
          borderStartEndRadius: 0,
          borderEndEndRadius: 0,
        },
        "&:not(:only-child)::after": {
          top: "4px",
          bottom: "4px",
          left: "auto",
          right: 0,
          width: "1px",
          height: "auto",
          background: dividerTokens.cutY,
        },
      },
    },
  },
});
export const spectating = style({
  color: ink.secondary,
  font: heading,
  whiteSpace: "nowrap",
});
export const cubeStill = style({
  width: "112px",
  height: "112px",
  objectFit: "contain",
  flexShrink: 0,
  marginInline: "-6px 4px",
  "@media": {
    [small]: { width: "76px", height: "76px" },
    [sideways]: { width: "68px", height: "68px" },
  },
});
export const countdownTrack = style({
  position: "absolute",
  // Clear of the rounded corners it runs between.
  insetInline: stage.shellRadius,
  bottom: 0,
  height: "2px",
  borderRadius: radius.pill,
  background: glass.divider,
  overflow: "hidden",
  pointerEvents: "none",
});
export const countdownFill = style({
  height: "100%",
  background: ink.gold,
  "@media": { [standardMotion]: { transition: "width 120ms linear" } },
});
export const deck = style({
  ...row,
  position: "relative",
  paddingLeft: "161px",
  minWidth: "278px",
  width: "clamp(320px, 36vw, 510px)",
  selectors: {
    '&[data-empty="true"]': {
      paddingLeft: 0,
      minWidth: "240px",
      width: "clamp(240px, 24vw, 340px)",
    },
  },
  "@media": {
    [narrow]: {
      paddingLeft: "98px",
      minWidth: "212px",
      selectors: {
        '&[data-empty="true"]': {
          paddingLeft: 0,
          minWidth: "200px",
        },
      },
    },
    [small]: {
      minWidth: 0,
      width: "100%",
      selectors: { '&[data-empty="true"]': { minWidth: 0, width: "100%" } },
    },
    [sideways]: {
      minWidth: 0,
      width: "100%",
      paddingLeft: "82px",
      selectors: { '&[data-empty="true"]': { minWidth: 0, width: "100%" } },
    },
  },
});
export const deckStill = style({
  position: "absolute",
  bottom: "-35px",
  left: "-40px",
  width: "219px",
  height: "219px",
  pointerEvents: "none",
  objectFit: "contain",
  "@media": {
    [narrow]: { width: "153px", height: "153px" },
    [small]: {
      width: "114px",
      height: "114px",
      bottom: "-24px",
      left: "-14px",
    },
    [sideways]: {
      width: "104px",
      height: "104px",
      bottom: "-19px",
      left: "-16px",
    },
  },
});
export const deckChoice = style({ minWidth: 0, width: "100%" });
globalStyle(deckChoice + " button[role=combobox]", {
  font: heading,
  paddingInline: "16px 14px",
  background: chrome.hover,
  boxShadow: "none",
  border: "1px solid " + glass.border,
  minWidth: "180px",
  maxWidth: "100%",
  width: "100%",
  transition: "background-color 140ms ease, border-color 140ms ease",
});
globalStyle(deckChoice + " button[role=combobox]:hover:not(:disabled)", {
  background: chrome.selected,
  borderColor: chrome.selectedBorder,
});
globalStyle(deckChoice + ' button[role=combobox][data-state="open"]', {
  background: chrome.selected,
  borderColor: chrome.selectedBorder,
});
globalStyle(deckChoice + " button[role=combobox] [aria-hidden=true]:has(img)", {
  display: "none",
});
globalStyle(deckChoice + " button[role=combobox] > span:first-child", {
  font: heading,
  color: ink.primary,
  minWidth: 0,
  overflow: "hidden",
  "@media": { [narrow]: { fontSize: type.md } },
});
globalStyle(deckChoice + " button[role=combobox][data-placeholder] > span:first-child", {
  color: ink.secondary,
  fontWeight: 500,
});
globalStyle(deckChoice + " button[role=combobox][data-variant=toolbar]", {
  height: "57px",
  borderRadius: radius.lg,
});
// Reserve one action slot for all states, including the countdown and Stop.
export const actions = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  flex: "0 0 288px",
  boxSizing: "border-box",
  paddingInline: "32px",
  maxWidth: "100%",
  "@media": {
    [narrow]: { flexBasis: "256px", paddingInline: "20px" },
    [small]: { flex: "none", padding: "14px 18px 16px" },
    [sideways]: { flex: "0 0 220px", padding: "0 16px" },
  },
});
export const ready = style({
  selectors: {
    "&&": { width: "100%", minWidth: 0, height: "57px", fontSize: t.type.lg, whiteSpace: "nowrap" },
  },
});
export const countdown = style({
  flex: "1 1 0",
  textAlign: "center",
  whiteSpace: "nowrap",
  color: ink.gold,
  font: "500 " + t.type.sm + "/1.3 " + font.face,
  fontVariantNumeric: "tabular-nums",
});
export const stop = style({
  selectors: {
    "&&": { flex: "0 0 100px", minWidth: 0, height: "57px", paddingInline: "10px" },
  },
});
export const stopIcon = style({
  width: "0.72em",
  height: "0.72em",
  background: "currentColor",
});
export const pack = style({
  ...touch,
  position: "relative",
  padding: "0 10px 0 130px",
  height: "104px",
  textAlign: "left",
  ":hover": { color: ink.goldBright },
  "@media": {
    [small]: { paddingLeft: "98px", height: "64px" },
    [sideways]: { paddingLeft: "82px", height: "64px" },
  },
});
export const packStill = style({
  position: "absolute",
  left: "-31px",
  bottom: 0,
  width: "181px",
  height: "181px",
  objectFit: "contain",
  "@media": {
    [small]: { width: "119px", height: "119px", left: "-12px", bottom: "-12px" },
    [sideways]: { width: "104px", height: "104px", left: "-14px", bottom: "-7px" },
  },
});
export const summary = style({
  ...column,
  gap: "5px",
  font: heading,
  maxWidth: "min(430px,48vw)",
});
globalStyle(summary + " > span", truncate);
export const waiting = style({
  ...column,
  gap: "5px",
  flex: 1,
  textAlign: "center",
});
globalStyle(waiting + " > strong", {
  font: "500 " + t.type.lg + "/1.25 " + font.display,
  whiteSpace: "nowrap",
});
// This never trades places with Ready, so the slot can grow to hold it.
globalStyle(`${actions}:has(> ${waiting})`, { flexBasis: "auto", minWidth: "256px" });
globalStyle(summary + " small, " + waiting + " small", {
  ...truncate,
  font: sub,
  color: ink.secondary,
});
/** Chat and Rules share one control, split like the one beside Invite. */
export const tools = style({
  ...surface,
  display: "flex",
  alignItems: "center",
  position: "absolute",
  bottom: "84px",
  right: "49px",
  height: "60px",
  padding: "4px",
  borderRadius: radius.pill,
  "@media": {
    [narrow]: { bottom: "152px", right: "23px" },
    [small]: {
      position: "sticky",
      zIndex: 3,
      flexShrink: 0,
      bottom: "12px",
      right: 0,
      alignSelf: "center",
    },
    [sideways]: {
      gridRow: 4,
      position: "relative",
      bottom: 0,
      right: 0,
      alignSelf: "center",
      height: "54px",
      margin: "0 20px 0 14px",
    },
  },
});
export const tool = style({
  ...touch,
  position: "relative",
  height: "100%",
  gap: "10px",
  font: "500 " + t.type.lg + "/1 " + font.face,
  paddingInline: "20px",
  borderRadius: radius.pill,
  whiteSpace: "nowrap",
  ":hover": { background: chrome.hover },
  selectors: {
    "&[aria-expanded=true]": {
      background: chrome.selected,
      color: ink.goldBright,
    },
    "& + &": { marginLeft: "9px" },
    "& + &::before": {
      content: '""',
      position: "absolute",
      left: "-5px",
      top: "50%",
      width: "1px",
      height: "24px",
      transform: "translateY(-50%)",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [sideways]: { fontSize: t.type.md, paddingInline: "14px", gap: "8px" },
  },
});
export const bell = style({ display: "inline-flex", position: "relative" });
export const panel = style({
  ...surface,
  ...column,
  position: "absolute",
  right: "49px",
  bottom: "181px",
  width: "456px",
  boxShadow: stage.shellShadow,
  overflow: "hidden",
  zIndex: 5,
  height: "min(661px,calc(100% - 311px))",
  selectors: {
    // Rules take the height they need, and no more than the page can spare.
    "&[data-short=true]": {
      height: "auto",
      maxHeight: "min(720px,calc(100% - 311px))",
    },
  },
  "@media": {
    [narrow]: {
      right: "23px",
      bottom: "225px",
      height: "min(661px,calc(100% - 337px))",
      selectors: {
        "&[data-short=true]": { maxHeight: "min(720px,calc(100% - 337px))" },
      },
    },
    [upright]: {
      height: "min(661px,calc(100% - 392px))",
      selectors: {
        "&[data-short=true]": { maxHeight: "min(720px,calc(100% - 392px))" },
      },
    },
    [small]: {
      position: "fixed",
      right: "13px",
      left: "13px",
      bottom: "93px",
      height: "min(64dvh,674px)",
      width: "auto",
      selectors: {
        "&[data-short=true]": { maxHeight: "min(64dvh,674px)" },
      },
    },
    [sideways]: {
      position: "absolute",
      top: "62px",
      right: "20px",
      bottom: "98px",
      left: "auto",
      width: "440px",
      height: "auto",
      selectors: {
        "&[data-short=true]": { top: "auto", maxHeight: "calc(100% - 160px)" },
      },
    },
  },
});

export const panelHeader = style([
  dividerBottom,
  {
    ...row,
    flexShrink: 0,
    gap: "4px",
    padding: "13px 14px 13px 24px",
    background: stage.showcaseBg,
    "@media": { [sideways]: { paddingBlock: "6px" } },
  },
]);
globalStyle(panelHeader + " h2", {
  font: heading,
  letterSpacing: "-0.01em",
  margin: 0,
  marginInlineEnd: "auto",
  minWidth: 0,
  overflowWrap: "anywhere",
});
globalStyle(panelHeader + " button", {
  ...touch,
  width: "44px",
  height: "44px",
  color: ink.secondary,
  flexShrink: 0,
});
globalStyle(panelHeader + " button:hover", {
  background: chrome.hover,
  color: ink.primary,
});
export const inspect = style({
  ...column,
  justifyContent: "center",
  alignItems: "center",
  flex: 1,
  gap: "10px",
  minHeight: 0,
  paddingBottom: "22px",
  background: stage.showcaseFallbackBg,
  color: ink.secondary,
});
export const product = style({
  width: "min(389px,60vw)",
  height: "min(389px,36vh)",
  minHeight: 0,
  ...touch,
});
export const searchField = style({ margin: "18px 21px 10px" });
export const results = style({
  flex: 1,
  minHeight: 0,
  padding: "0 13px 13px",
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: chrome.scrollbar + " transparent",
});
globalStyle(results + " button", {
  ...touch,
  justifyContent: "start",
  padding: "5px 13px 5px 5px",
  width: "100%",
  font: sub,
});
globalStyle(results + " button:hover", { background: chrome.hover });
globalStyle(results + " small", {
  marginLeft: "auto",
  fontSize: type.xs,
  color: ink.secondary,
  whiteSpace: "nowrap",
});

export const allowance = style({
  position: "absolute",
  bottom: "74px",
  left: "44px",
  zIndex: 4,
  textShadow: glow,
  "@media": {
    [narrow]: { left: "21px", bottom: "153px" },
    [small]: {
      position: "relative",
      left: 0,
      bottom: 0,
      alignSelf: "center",
      maxWidth: "100%",
      boxSizing: "border-box",
      padding: "0 16px",
      // It scrolls behind the pinned dock until its details are open.
      zIndex: 1,
      selectors: { "&:has([aria-expanded=true])": { zIndex: 4 } },
    },
    [sideways]: {
      zIndex: 4,
      gridColumn: "1 / -1",
      gridRow: 3,
      position: "relative",
      left: 0,
      bottom: 0,
      justifySelf: "start",
      padding: "0 16px 6px",
    },
  },
});
export const usage = style({
  ...touch,
  gap: "6px",
  padding: "8px 16px 8px 5px",
  font: sub,
  textAlign: "left",
  textShadow: glow,
  ":hover": { background: glass.recessed },
  selectors: { "&[aria-expanded=true]": { background: glass.recessed } },
  "@media": { [sideways]: { padding: "4px 8px" } },
});
// One line here: the seats need the height more than the bot's portrait does.
globalStyle(usage + " > :first-child", {
  "@media": { [sideways]: { display: "none" } },
});
globalStyle(usage + " > :last-child", {
  "@media": {
    [sideways]: { display: "flex", alignItems: "center", gap: "12px" },
  },
});
export const usageSummary = style({
  ...row,
  color: ink.secondary,
  marginTop: "5px",
  gap: "10px",
  "@media": { [sideways]: { marginTop: 0 } },
});
export const usageToggle = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  fontSize: type.xs,
  color: ink.goldBright,
  flexShrink: 0,
});
export const usageToggleLabel = style({
  display: "inline-grid",
  placeItems: "center start",
});
export const usageToggleText = style({
  gridArea: "1 / 1",
  selectors: {
    '&[data-hidden="true"]': {
      visibility: "hidden",
    },
  },
});
export const usageChevron = style({
  flexShrink: 0,
  transition: "transform 160ms ease",
  selectors: {
    '&[data-open="true"]': {
      transform: "rotate(180deg)",
    },
  },
});
globalStyle(usageSummary + " [data-empty=true]", {
  color: t.status.warningInk,
});
export const resetInfo = style({
  ...row,
  fontSize: type.xs,
  paddingLeft: "74px",
  color: ink.secondary,
  whiteSpace: "nowrap",
});
export const membership = style({
  ...row,
  fontWeight: 600,
  gap: "8px",
  color: ink.goldBright,
  textDecoration: "none",
  ":hover": { textDecoration: "underline" },
});
export const retry = style({
  ...touch,
  color: ink.goldBright,
  paddingLeft: "74px",
  font: sub,
});
export const allowancePanel = style({
  ...surface,
  position: "absolute",
  bottom: "calc(100% + 16px)",
  left: "10px",
  width: "min(453px,92vw)",
  boxShadow: stage.shellShadow,
  overflow: "hidden",
  "@media": {
    [small]: { left: "50%", transform: "translateX(-50%)" },
    [sideways]: { left: "16px", transform: "none" },
  },
});
export const balance = style({
  ...column,
  font: sub,
  color: ink.secondary,
  padding: "17px 26px",
  gap: "12px",
});
globalStyle(balance + " > div", { ...row, justifyContent: "space-between" });
globalStyle(balance + " > strong", { color: ink.primary });

/** Quiet obsidian cooldown card surfaced ONLY when the silent Basic Bot daily cap is hit. */
export const basicCooldownNotice = style({
  ...row,
  ...surface,
  borderColor: t.status.warningBorder,
  borderRadius: radius.lg,
  padding: "9px 15px 9px 10px",
  marginBottom: "10px",
  gap: "11px",
  boxSizing: "border-box",
  maxWidth: "430px",
  "@media": { [small]: { maxWidth: "100%" } },
});
export const basicCooldownSeal = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  filter: "brightness(1.45)",
});
export const basicCooldownBadge = style({
  position: "absolute",
  right: "-2px",
  bottom: "-2px",
  width: "20px",
  height: "20px",
  borderRadius: radius.pill,
  display: "grid",
  placeItems: "center",
  background: stage.showcaseBg,
  border: "1px solid " + t.status.warningBorder,
  color: t.status.warningInk,
});
export const basicCooldownText = style({
  ...column,
  gap: "2px",
  font: sub,
  textAlign: "left",
});
globalStyle(basicCooldownText + " > strong", {
  color: ink.primary,
  fontWeight: 600,
  fontSize: type.sm,
});
globalStyle(basicCooldownText + " > span", {
  color: t.status.warningInk,
  fontSize: type.xs,
  whiteSpace: "nowrap",
  "@media": { [small]: { whiteSpace: "normal" } },
});
export const basicCooldownNote = style([
  dividerTop,
  {
    paddingTop: "11px",
    color: t.status.warningInk,
    fontSize: type.xs,
  },
]);

export const mask = style({ color: ink.muted });
export const seatMenu = style({ minWidth: "258px" });
globalStyle(seatMenu + " button[role=menuitem]", {
  fontSize: t.type.xl,
  minHeight: "54px",
  justifyContent: "flex-start",
});
// Only the 3D model needs magnification to match the baked portrait ring
// underneath it during the fade-in when a bot joins.
globalStyle(seal + "[data-bot=true] [data-seal] canvas", { transform: "scale(1.17)" });
globalStyle(lineup + "[data-assigned=true]", { paddingBottom: "1.6%" });
globalStyle(lineup + "[data-large=true] " + person + "::before", {
  inset: "-23% -24% -25%",
  background:
    "radial-gradient(ellipse closest-side," +
    glass.elevated +
    "," +
    glass.panel +
    " 48%,transparent)",
});
globalStyle(panel + " [role=log] > div:first-child", { marginTop: "auto" });
globalStyle(panel + " [role=log] > div:last-child", { marginBottom: "8px" });
globalStyle(panel + " textarea, " + panel + " [data-pos]", {
  fontSize: t.type.lg,
});
globalStyle(panel + "[data-pack=true]", {
  height: "min(550px,calc(100% - 330px))",
  "@media": { [sideways]: { height: "auto" } },
});
globalStyle(panel + "[data-search=true]", {
  height: "min(706px,calc(100% - 330px))",
});
globalStyle(balance + " " + membership, {
  position: "relative",
  paddingTop: "13px",
});
globalStyle(balance + " " + membership + "::before", {
  content: '""',
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  height: "1px",
  background: dividerTokens.cutX,
  pointerEvents: "none",
});
