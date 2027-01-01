import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

/**
 * Market Predictions: the odds on each tile and the Yes or No choice in the
 * inspector, plus the parts of Create prediction. Tiles, chambers and ledgers
 * come from market.css.ts.
 */
const TOOLBAR_STACKED = "cards (inline-size < 52rem)";
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  display: "inline-block",
  width: "28px",
  height: "28px",
  borderRadius: "50%",
  border: `2px solid ${t.color.formEdge}`,
  borderTopColor: t.ink.ivory,
  "@media": { [standardMotion]: { animation: `${spin} 0.9s linear infinite` } },
});
export const appending = style({
  display: "flex",
  justifyContent: "center",
  padding: "24px 0 8px",
});

/* -------------------------------------------------------------------------- */
/* Create prediction dialog (shares the Market split stage in market.css.ts)  */
/* -------------------------------------------------------------------------- */

export const createQuestionTitle = style({
  fontSize: t.type.xl,
  lineHeight: 1.22,
});

export const createFieldPair = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
  gap: "14px",
  "@media": {
    "(max-width: 360px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});
export const createDateField = style({
  display: "grid",
  alignContent: "start",
  gap: "8px",
  minWidth: 0,
});

export const createCurrencyPrefix = style({
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  color: t.ink.gold,
  userSelect: "none",
  WebkitUserSelect: "none",
});

/** A button drawn as the field beside it, so the pair reads as one row. */
export const createDateTrigger = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  minWidth: 0,
  height: t.size.control,
  padding: "0 14px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.fieldEdge}`,
  backgroundColor: t.color.field,
  boxShadow:
    "inset 0 2px 8px rgba(0, 0, 0, 0.42), 0 1px 0 rgba(255, 248, 228, 0.18)",
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 600,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { borderColor: t.chrome.selectedBorder },
    '&[aria-expanded="true"]': {
      borderColor: t.color.goldEdge,
      backgroundColor: t.glass.elevated,
    },
    '&[data-invalid="true"]': { borderColor: t.status.dangerInk },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      transition: "border-color 140ms ease, background-color 140ms ease",
    },
  },
});
globalStyle(`${createDateTrigger} svg`, {
  width: "16px",
  height: "16px",
  flexShrink: 0,
  color: t.ink.gold,
});

export const createDateValue = style({
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-empty="true"]': {
      color: t.ink.quiet,
      fontWeight: 400,
    },
  },
});

export const createCalendar = style({
  position: "fixed",
  inset: "auto",
  margin: 0,
  zIndex: 400,
  boxSizing: "border-box",
  padding: "14px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.elevated,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.modal,
});

export const createCalendarHead = style({
  display: "grid",
  gridTemplateColumns: "auto 1fr auto",
  alignItems: "center",
  marginBottom: "8px",
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  color: t.ink.primary,
  textAlign: "center",
});

export const createMonthBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  border: 0,
  borderRadius: t.radius.md,
  backgroundColor: "transparent",
  color: t.ink.ivory,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: "rgba(255, 255, 255, 0.09)" },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.3, cursor: "default" },
  },
});
globalStyle(`${createMonthBtn} svg`, {
  width: "16px",
  height: "16px",
});

export const createWeekdays = style({
  display: "grid",
  gridTemplateColumns: "repeat(7, 1fr)",
  paddingBlock: "10px 4px",
  background: `${dividerTokens.cutX} top / 100% 1px no-repeat`,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: t.ink.muted,
  textAlign: "center",
});

export const createDays = style({
  display: "grid",
  gridTemplateColumns: "repeat(7, 1fr)",
  gap: "2px",
});

export const createDay = style({
  appearance: "none",
  height: "36px",
  border: 0,
  borderRadius: t.radius.md,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: "rgba(255, 255, 255, 0.10)" },
    "&:focus-visible": focus,
    "&:disabled": { color: "rgba(255, 255, 255, 0.22)", cursor: "default" },
    '&[aria-selected="true"]': {
      backgroundColor: t.ink.ivory,
      color: t.ink.inverse,
      fontWeight: 600,
    },
  },
});

/* -------------------------------------------------------------------------- */
/* Gallery: each question with its odds                                       */
/* -------------------------------------------------------------------------- */

export const toolbarSelectWrap = style({
  width: t.size.toolbarSelectSm,
  flexShrink: 0,
  "@container": {
    [TOOLBAR_STACKED]: { flex: "1 1 150px", width: "auto", minWidth: 0 },
  },
});
globalStyle(`${toolbarSelectWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const toolbarSortWrap = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
  "@container": {
    [TOOLBAR_STACKED]: { flex: "1 1 150px", width: "auto", minWidth: 0 },
  },
});
globalStyle(`${toolbarSortWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const splitTileGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "16px",
  alignContent: "start",
  "@media": {
    "(max-width: 640px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12px",
    },
  },
});

export const splitTileBody = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  minInlineSize: 0,
  padding: "14px 18px 0",
});

export const splitTileQuestion = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.26 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
  display: "-webkit-box",
  WebkitLineClamp: 3,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
});

export const splitTilePrinting = style({
  display: "flex",
  alignItems: "center",
  gap: "5px",
  fontSize: t.type.xs,
  lineHeight: 1.3,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
// A set badge is set solid, which cuts the descenders off a name it has to clip.
globalStyle(`${splitTilePrinting} > span`, { lineHeight: 1.35 });

export const tileOddsFooter = style({
  display: "flex",
  flexDirection: "column",
  gap: "9px",
  padding: "12px 18px 18px",
});

export const tileOddsLabels = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "8px",
  fontSize: t.type.sm,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.15,
});

const oddsLabel = (ink: string) =>
  style({
    color: ink,
    selectors: {
      '&[data-picked="true"]': { fontWeight: 700 },
      '&[data-dimmed="true"]': { color: t.ink.quiet },
    },
  });
export const tileOddsYesLabel = oddsLabel(t.status.successInk);
export const tileOddsNoLabel = oddsLabel(t.status.dangerInk);

export const tileAccentBar = style({
  display: "flex",
  width: "100%",
  height: "4px",
  borderRadius: t.radius.pill,
  overflow: "hidden",
  gap: "2px",
});

const oddsFill = (ink: string) =>
  style({
    height: "100%",
    backgroundColor: tint(ink, 72),
    selectors: {
      '&[data-picked="true"]': { backgroundColor: ink },
      '&[data-dimmed="true"]': { opacity: 0.38 },
    },
    "@media": {
      [standardMotion]: { transition: "width 200ms ease, opacity 160ms ease" },
    },
  });
export const tileAccentYes = oddsFill(t.status.successInk);
export const tileAccentNo = oddsFill(t.status.dangerInk);

export const tileResolvedLine = style({
  padding: "12px 18px 18px",
  fontSize: t.type.sm,
  fontWeight: 600,
  lineHeight: 1.2,
  color: t.ink.secondary,
  selectors: {
    '&[data-tone="yes"]': { color: t.status.successInk },
    '&[data-tone="no"]': { color: t.status.dangerInk },
  },
});

/* -------------------------------------------------------------------------- */
/* Inspector: choosing a side                                                 */
/* -------------------------------------------------------------------------- */

const sideTones = {
  yes: {
    borderColor: t.status.successBorder,
    backgroundColor: t.status.successFill,
    color: t.status.successInk,
  },
  no: {
    borderColor: t.status.dangerBorder,
    backgroundColor: t.status.dangerFill,
    color: t.status.dangerInk,
  },
} as const;

export const sideSegmented = style({
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  gap: "4px",
  padding: "4px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
});

export const sideSegment = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  height: t.size.compact,
  padding: "0 12px",
  border: "1px solid transparent",
  borderRadius: t.radius.sm,
  backgroundColor: "transparent",
  color: t.ink.muted,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  selectors: {
    '&[data-side="yes"][aria-pressed="true"]': sideTones.yes,
    '&[data-side="no"][aria-pressed="true"]': sideTones.no,
    "&:disabled": { opacity: 0.45, cursor: "default" },
    "&:focus-visible": focus,
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        '&:hover:not(:disabled):not([aria-pressed="true"])': {
          color: t.ink.primary,
          backgroundColor: t.chrome.hover,
        },
      },
    },
    [standardMotion]: {
      transition:
        "color 140ms ease, background-color 140ms ease, border-color 140ms ease",
    },
    "(pointer: coarse)": { height: "44PX" },
  },
});

export const sideCost = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  lineHeight: 1,
  color: t.ink.gold,
});

export const ledgerCoins = style({
  selectors: { "&&": { fontSize: t.type.md } },
});

/** The side already taken, in the colours it was chosen in. */
export const betSide = style({
  flexShrink: 0,
  padding: "7px 18px",
  borderRadius: t.radius.pill,
  border: "1px solid transparent",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1.1,
  selectors: {
    '&[data-side="yes"]': sideTones.yes,
    '&[data-side="no"]': sideTones.no,
  },
});
