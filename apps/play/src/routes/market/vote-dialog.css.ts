import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

/**
 * The quarterly supply vote as one split stage: the voter's own ballot fills
 * the chamber on the left, and the sets it can hold stand on the right. A phone
 * keeps the sets on top and docks the ballot beneath them.
 */
const compact = ':root[data-shell="compact"] &';
const sideways =
  ':root[data-shell="compact"][data-orientation="landscape"] &';
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const goldEdge = tint(t.ink.goldBright, 56);
const cardCanvas =
  "radial-gradient(120% 90% at 50% 20%, rgba(36, 44, 62, 0.55) 0%, rgba(12, 15, 22, 0.94) 100%)";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

const ellipsis = {
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
} as const;

const symbolMask = {
  flexShrink: 0,
  display: "inline-block",
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
} as const;

const scroller = {
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
} as const;

/* -------------------------------------------------------------------------- */
/* Frame                                                                      */
/* -------------------------------------------------------------------------- */

export const dialog = style({
  selectors: {
    "&&": {
      background: stage.shellBg,
      backgroundColor: stage.shellBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      width: "min(1120px, 94vw)",
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    ':root[data-shell="compact"] &&&[data-presentation="dialog"]': {
      width: "min(640px, calc(100% - 24px))",
    },
  },
});
/** A single sentence needs a smaller frame than a ballot does. */
export const dialogQuiet = style({
  selectors: {
    '&&&[data-presentation="dialog"]': { width: "min(760px, 92vw)" },
  },
});
globalStyle(`${dialog} > [data-dialog-body]`, {
  padding: 0,
  overflow: "hidden",
});

export const split = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 348px) minmax(0, 1fr)",
  gridTemplateRows: "auto minmax(0, 1fr) auto",
  gridTemplateAreas: '"head main" "slots main" "save main"',
  height: "min(780px, calc(100dvh - 32PX))",
  color: t.ink.primary,
  fontFamily: t.font.face,
  selectors: {
    '&[data-view="hero"]': {
      gridTemplateRows: "minmax(0, 1fr)",
      gridTemplateAreas: '"head main"',
    },
    '&[data-view="quiet"]': {
      gridTemplateRows: "minmax(0, 1fr)",
      gridTemplateAreas: '"head main"',
      height: "min(400px, calc(100dvh - 32PX))",
    },
    [compact]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateRows: "auto minmax(0, 1fr) auto auto",
      gridTemplateAreas: '"head" "main" "slots" "save"',
      // Clears the drawer's own margin and handle.
      height: "calc(100dvh - 48PX - env(safe-area-inset-bottom, 0px))",
    },
    ':root[data-shell="compact"] &[data-view="hero"]': {
      gridTemplateRows: "auto minmax(0, 1fr)",
      gridTemplateAreas: '"head" "main"',
    },
    ':root[data-shell="compact"] &[data-view="quiet"]': {
      gridTemplateRows: "auto auto",
      gridTemplateAreas: '"head" "main"',
      height: "auto",
    },
    [sideways]: {
      gridTemplateColumns: "minmax(0, 38%) minmax(0, 62%)",
      gridTemplateRows: "auto minmax(0, 1fr) auto",
      gridTemplateAreas: '"head main" "slots main" "save main"',
    },
    ':root[data-shell="compact"][data-orientation="landscape"] &[data-view]:not([data-view="ballot"])':
      {
        gridTemplateColumns: "minmax(0, 38%) minmax(0, 62%)",
        gridTemplateRows: "minmax(0, 1fr)",
        gridTemplateAreas: '"head main"',
      },
  },
});

/** The chamber behind the ballot, lit by the last set chosen. */
export const chamber = style({
  position: "relative",
  isolation: "isolate",
  gridColumn: "1",
  gridRow: "1 / -1",
  overflow: "hidden",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  pointerEvents: "none",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      zIndex: 2,
      background: dividerTokens.cutY,
    },
    [compact]: { gridRow: "1" },
    [`${compact}::after`]: {
      top: "auto",
      bottom: 0,
      left: "4px",
      right: "4px",
      width: "auto",
      height: "1px",
      background: dividerTokens.cutX,
    },
    [sideways]: { gridRow: "1 / -1" },
    [`${sideways}::after`]: {
      top: "4px",
      bottom: "4px",
      left: "auto",
      right: 0,
      width: "1px",
      height: "auto",
      background: dividerTokens.cutY,
    },
  },
});
export const chamberGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 62% 48% at 50% 42%, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 4)} 54%, transparent)`,
});

/* -------------------------------------------------------------------------- */
/* Ballot                                                                     */
/* -------------------------------------------------------------------------- */

export const head = style({
  gridArea: "head",
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "7px",
  minWidth: 0,
  padding: "30px 30px 22px",
  selectors: {
    // With no ballot to fill the chamber, its title stands at the foot.
    [`${split}:not([data-view="ballot"]) > &`]: {
      alignItems: "center",
      justifyContent: "flex-end",
      padding: "30px 26px 34px",
      textAlign: "center",
    },
    [compact]: { padding: "20px 60px 18px 22px", gap: "5px" },
    [`:root[data-shell="compact"] ${split}:not([data-view="ballot"]) > &`]: {
      alignItems: "flex-start",
      padding: "20px 60px 18px 22px",
      textAlign: "start",
    },
    [sideways]: { padding: "16px 18px 12px" },
    [`:root[data-shell="compact"][data-orientation="landscape"] ${split}:not([data-view="ballot"]) > &`]:
      {
        alignItems: "center",
        padding: "16px 18px 24px",
        textAlign: "center",
      },
  },
});
export const headMark = style({
  flex: 1,
  display: "grid",
  placeItems: "center",
  color: t.ink.gold,
  selectors: {
    [compact]: { flex: "none", display: "none" },
    [sideways]: { flex: 1, display: "grid" },
  },
});
globalStyle(`${headMark} svg`, {
  width: "88px",
  height: "88px",
  filter: `drop-shadow(0 10px 26px ${tint(t.ink.gold, 26)})`,
});
export const eyebrow = style({
  color: t.ink.gold,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
});
export const title = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.16 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  textWrap: "balance",
  selectors: { [compact]: { fontSize: t.type.xl } },
});
export const detail = style({
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
});

export const slots = style({
  ...scroller,
  gridArea: "slots",
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  minHeight: 0,
  padding: "2px 30px 16px",
  selectors: {
    [compact]: {
      flexDirection: "row",
      flexWrap: "wrap",
      gap: "12px 10px",
      overflow: "visible",
      padding: "14px 22px 0",
    },
    [sideways]: {
      flexDirection: "column",
      flexWrap: "nowrap",
      overflowY: "auto",
      gap: "12px",
      padding: "2px 18px 12px",
    },
  },
});

export const slotGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  minWidth: 0,
  selectors: {
    // Every slot takes an equal share of the phone's dock.
    [compact]: { flex: "1 1 0" },
    ':root[data-shell="compact"] &[data-quota="2"]': { flex: "2 1 10px" },
    ':root[data-shell="compact"] &[data-included]': { flex: "1 1 100%" },
    [sideways]: { flex: "none" },
    ':root[data-shell="compact"][data-orientation="landscape"] &[data-quota], :root[data-shell="compact"][data-orientation="landscape"] &[data-included]':
      { flex: "none" },
  },
});
export const slotLabel = style({
  color: t.ink.muted,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  ...ellipsis,
  selectors: {
    [`${slotGroup}[data-active] > &`]: { color: t.ink.gold },
  },
});
export const slotList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  minWidth: 0,
  selectors: {
    [compact]: { flexDirection: "row" },
    [sideways]: { flexDirection: "column" },
  },
});

export const slot = style({
  appearance: "none",
  position: "relative",
  isolation: "isolate",
  boxSizing: "border-box",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  minWidth: 0,
  height: "46px",
  flexShrink: 0,
  padding: "0 12px 0 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: cardCanvas,
  color: t.ink.primary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  textAlign: "start",
  overflow: "hidden",
  selectors: {
    [compact]: {
      flex: "1 1 0",
      justifyContent: "center",
      height: "44PX",
      padding: "0 8px",
      gap: "7px",
    },
    [sideways]: {
      flex: "none",
      justifyContent: "flex-start",
      height: "38px",
      padding: "0 12px",
    },
  },
});
export const slotFilled = style({
  borderColor: goldEdge,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { borderColor: t.ink.goldBright },
    "&:disabled": { cursor: "default" },
    "&:focus-visible": focus,
  },
});
export const slotEmpty = style({
  background: t.glass.recessed,
  borderColor: t.color.formEdge,
  borderStyle: "dashed",
  color: t.ink.muted,
  cursor: "pointer",
  selectors: {
    "&:hover": { borderColor: goldEdge, color: t.ink.goldBright },
    "&:focus-visible": focus,
  },
});
globalStyle(`${slot} > svg`, {
  flexShrink: 0,
  width: "16px",
  height: "16px",
});
globalStyle(`${slotFilled} > svg`, {
  color: t.ink.secondary,
});
globalStyle(`:root[data-orientation="portrait"][data-shell="compact"] ${slotFilled} > svg`, {
  display: "none",
});
export const slotArt = style({
  position: "absolute",
  inset: 0,
  zIndex: -1,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "center 32%",
  opacity: 0,
  maskImage: "linear-gradient(90deg, rgba(0,0,0,.28), #000)",
  WebkitMaskImage: "linear-gradient(90deg, rgba(0,0,0,.28), #000)",
  filter: "brightness(.62)",
  pointerEvents: "none",
  selectors: { '&[data-loaded="true"]': { opacity: 1 } },
  "@media": { [standardMotion]: { transition: "opacity 260ms ease" } },
});
export const slotSymbol = style({
  ...symbolMask,
  width: "18px",
  height: "18px",
  backgroundColor: t.ink.gold,
});
export const slotName = style({
  ...ellipsis,
  flex: 1,
  textShadow: "0 1px 6px rgba(0, 0, 0, 0.8)",
  selectors: {
    [compact]: { display: "none" },
    [sideways]: { display: "block" },
    [`${slotEmpty} > &`]: { textShadow: "none" },
  },
});
/** A phone's slots are only wide enough for the set's code. */
export const slotCode = style({
  display: "none",
  font: `600 ${t.type.xs}/1 ${t.font.mono}`,
  selectors: {
    [compact]: { display: "inline" },
    [sideways]: { display: "none" },
  },
});

export const save = style([
  dividerTop,
  {
    gridArea: "save",
    padding: "20px 30px 28px",
    selectors: {
      [compact]: { padding: "16px 22px 20px", marginTop: "16px" },
      [sideways]: { padding: "12px 18px 14px", marginTop: 0 },
    },
  },
]);
export const saveAction = style({ width: "100%" });

/* -------------------------------------------------------------------------- */
/* Sets to choose from                                                        */
/* -------------------------------------------------------------------------- */

export const main = style({
  gridArea: "main",
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  minWidth: 0,
  minHeight: 0,
  padding: "24px 28px 0",
  backgroundColor: stage.controlsBg,
  selectors: {
    [compact]: { padding: "16px 22px 0", gap: "12px" },
    [sideways]: { padding: "14px 18px 0", gap: "10px" },
  },
});

export const tabs = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  padding: "3px",
  // The dialog's close button holds the corner.
  marginInlineEnd: "36px",
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.recessed,
  selectors: {
    [compact]: { marginInlineEnd: 0 },
    [sideways]: { marginInlineEnd: "48PX" },
  },
});
export const tab = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  minWidth: 0,
  minHeight: "42px",
  padding: "0 10px",
  border: 0,
  borderRadius: t.radius.pill,
  background: "transparent",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover": { color: t.ink.primary },
    '&[aria-selected="true"]': {
      color: t.ink.goldBright,
      background: `linear-gradient(${tint(t.ink.ivory, 18)}, ${tint(t.ink.gold, 10)})`,
      boxShadow: `inset 0 0 0 1px ${goldEdge}`,
    },
    "&:focus-visible": focus,
    [compact]: { gap: "7px", padding: "0 6px" },
  },
  "@media": {
    [standardMotion]: { transition: "color 140ms ease" },
    "(pointer: coarse)": { minHeight: "44PX" },
  },
});
export const tabLabel = style(ellipsis);
/** One pip per pick the category allows. */
export const pips = style({
  display: "inline-flex",
  gap: "4px",
  flexShrink: 0,
});
export const pip = style({
  width: "7PX",
  height: "7PX",
  boxSizing: "border-box",
  borderRadius: t.radius.pill,
  border: "1px solid currentColor",
  opacity: 0.6,
  selectors: {
    "&[data-filled]": {
      borderColor: t.ink.gold,
      backgroundColor: t.ink.gold,
      opacity: 1,
    },
  },
});

export const gridScroll = style({
  ...scroller,
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  // Room for a selected card's ring and a focus outline inside the scroller.
  margin: "0 -10px 0 -4px",
  padding: "4px 10px 28px 4px",
  maskImage: "linear-gradient(180deg, #000 calc(100% - 28px), transparent)",
  WebkitMaskImage:
    "linear-gradient(180deg, #000 calc(100% - 28px), transparent)",
});

export const grid = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "14px",
  selectors: {
    [compact]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "12px",
    },
  },
});

export const cardItem = style({
  minWidth: 0,
});

export const card = style({
  appearance: "none",
  position: "relative",
  width: "100%",
  aspectRatio: "16 / 10.6",
  display: "flex",
  flexDirection: "column",
  justifyContent: "flex-end",
  padding: "12px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: cardCanvas,
  color: t.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  overflow: "hidden",
  isolation: "isolate",
  selectors: {
    "&:hover:not(:disabled)": { borderColor: goldEdge },
    '&[aria-checked="true"]': {
      borderColor: t.ink.gold,
      boxShadow: `0 0 0 1px ${t.ink.gold}, 0 0 26px ${tint(t.ink.gold, 16)}`,
    },
    "&:disabled": { cursor: "default" },
    '&:disabled:not([aria-checked="true"])': { opacity: 0.42 },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      transition:
        "border-color 150ms ease, box-shadow 150ms ease, opacity 150ms ease",
    },
  },
});

export const cardArt = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "center 28%",
  opacity: 0,
  zIndex: 0,
  pointerEvents: "none",
  selectors: {
    '&[data-loaded="true"]': { opacity: 0.84 },
    [`${card}:hover:not(:disabled) &[data-loaded="true"]`]: { opacity: 1 },
    [`${card}[aria-checked="true"] &[data-loaded="true"]`]: { opacity: 1 },
  },
  "@media": { [standardMotion]: { transition: "opacity 260ms ease" } },
});

export const cardScrim = style({
  position: "absolute",
  inset: 0,
  background:
    "linear-gradient(180deg, rgba(10, 13, 19, 0.1) 0%, rgba(10, 13, 19, 0.34) 46%, rgba(10, 13, 19, 0.94) 100%)",
  zIndex: 1,
  pointerEvents: "none",
});

export const cardCheck = style({
  position: "absolute",
  top: "10px",
  right: "10px",
  zIndex: 2,
  display: "grid",
  placeItems: "center",
  width: "26px",
  height: "26px",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.ivory, 40)}`,
  backgroundColor: t.glass.control,
  color: t.ink.inverse,
  selectors: {
    [`${card}[aria-checked="true"] &`]: {
      borderColor: t.ink.gold,
      backgroundColor: t.ink.gold,
    },
    [`${card}:disabled:not([aria-checked="true"]) &`]: { display: "none" },
  },
});

export const cardFooter = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
});

export const cardName = style({
  font: `500 ${t.type.md}/1.2 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
  ...ellipsis,
  selectors: { [compact]: { fontSize: t.type.sm } },
});

export const cardMeta = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  letterSpacing: "0.02em",
  color: t.ink.secondary,
});

export const cardSymbol = style({
  ...symbolMask,
  width: "15px",
  height: "15px",
  backgroundColor: t.ink.secondary,
  selectors: {
    [`${card}[aria-checked="true"] &`]: { backgroundColor: t.ink.gold },
  },
});

export const centered = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  padding: "24px 16px 48px",
  textAlign: "center",
  color: t.ink.muted,
  fontSize: t.type.sm,
  selectors: {
    [`${split}[data-view="quiet"] &`]: { paddingBottom: "24px" },
    ':root[data-shell="compact"] &': { minHeight: "170px" },
  },
});
export const quietTitle = style({
  margin: 0,
  maxWidth: "20em",
  font: `500 ${t.type.xl}/1.3 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textWrap: "balance",
  color: t.ink.primary,
});
export const quietBody = style({
  margin: 0,
  color: t.ink.secondary,
});

/* -------------------------------------------------------------------------- */
/* Results                                                                    */
/* -------------------------------------------------------------------------- */

export const results = style({
  ...scroller,
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "24px",
  marginInlineEnd: "-10px",
  padding: "4px 10px 28px 0",
});

export const resultsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
});

export const resultsIncludedSection = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: "14px",
    paddingTop: "22px",
  },
]);

export const resultsGrid = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "14px",
  selectors: {
    ':root[data-device="phone"][data-orientation="portrait"] &': {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const resultCard = style({
  position: "relative",
  minWidth: 0,
  aspectRatio: "16 / 7",
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  padding: "13px 15px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: cardCanvas,
  overflow: "hidden",
  isolation: "isolate",
  selectors: {
    // An odd set out takes the whole row rather than leaving a gap beside it.
    ':root:not([data-device="phone"][data-orientation="portrait"]) &:last-child:nth-child(odd)':
      { gridColumn: "1 / -1", aspectRatio: "32 / 7" },
  },
});

export const resultCardTop = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

const resultTag = {
  display: "inline-flex",
  alignItems: "center",
  padding: "5px 10px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.elevated,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  whiteSpace: "nowrap",
} as const;
export const resultBucketTag = style({
  ...resultTag,
  color: t.ink.secondary,
});
export const resultVotes = style({
  ...resultTag,
  color: t.ink.goldBright,
  fontVariantNumeric: "tabular-nums",
});

export const resultCardFooter = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minWidth: 0,
});

export const resultCardName = style({
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
  ...ellipsis,
});

export const resultCardMetaRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  minWidth: 0,
});

export const resultPacks = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  whiteSpace: "nowrap",
});
