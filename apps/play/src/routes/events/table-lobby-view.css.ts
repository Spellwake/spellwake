import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import * as prize from "./prize-breakdown.css";

/** What a seated player reads in the floating Rules, Prizes and Chat panel. */

/** Long card and pack names take a second line before they are cut. */
const twoLines = {
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
} as const;
const hairline = {
  content: '""',
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  height: "1px",
  background: dividerTokens.cutX,
  pointerEvents: "none",
} as const;
const well = {
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
} as const;

export const body = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "24px",
  padding: "20px 24px 24px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});
globalStyle(`${body} > *`, { flexShrink: 0 });

export const section = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
});
export const sectionHead = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  flexWrap: "wrap",
  gap: "4px 12px",
});
export const sectionTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
});
export const sectionNote = style({
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

/** A recessed card of labelled facts, as in the table dialogs. */
export const ledger = style({ ...well, margin: 0, padding: "2px 18px" });
export const row = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  minHeight: "52px",
  padding: "10px 0",
  boxSizing: "border-box",
  selectors: { "& + &::before": hairline },
});
export const key = style({
  flexShrink: 0,
  color: t.ink.muted,
  font: `500 ${t.type.md}/1.3 ${t.font.face}`,
});
export const value = style({
  margin: 0,
  minWidth: 0,
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.3 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  overflowWrap: "anywhere",
});

/* Prizes: listed cards and packs, then the coins, in one ledger. */
export const prizeRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minHeight: "52px",
  padding: "8px 0",
  boxSizing: "border-box",
  selectors: { "& + &::before": hairline },
});
globalStyle(`${ledger} > ${prize.prizeList}`, { gap: 0 });
globalStyle(`${ledger} > ${prize.prizeList} > ${prize.prizeRow}`, {
  position: "relative",
  minHeight: "52px",
  padding: "8px 0",
  border: 0,
  borderRadius: 0,
  backgroundColor: "transparent",
});
globalStyle(
  `${ledger} > ${prize.prizeList} > ${prize.prizeRow} + ${prize.prizeRow}::before, ${ledger} > * + ${prize.prizeList} > ${prize.prizeRow}:first-child::before`,
  hairline,
);
export const prizeThumb = style({
  width: "42px",
  height: "56px",
  padding: 0,
  border: 0,
  borderRadius: t.radius.sm,
  background: "transparent",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  cursor: "zoom-in",
  overflow: "hidden",
});
export const prizeThumbImage = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  borderRadius: t.radius.sm,
});
export const prizeInfo = style({
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
});
export const prizeName = style({
  ...twoLines,
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
});
export const quantity = style({
  flexShrink: 0,
  color: t.ink.secondary,
  font: `600 ${t.type.sm}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
export const prizeCoins = style({
  marginLeft: "auto",
  selectors: { "&&": { fontSize: t.type.sm, fontWeight: 600 } },
});

/* Packs */
export const packs = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "10px",
});
export const pack = style({
  ...well,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  minWidth: 0,
  padding: "14px 10px 12px",
  textAlign: "center",
});
export const packButton = style({
  width: "84px",
  height: "104px",
  padding: 0,
  border: 0,
  borderRadius: t.radius.sm,
  background: "transparent",
  cursor: "zoom-in",
  "@media": { [standardMotion]: { transition: "transform 160ms ease" } },
  selectors: { "&:hover": { transform: "scale(1.04)" } },
});
export const packName = style({
  maxWidth: "100%",
  color: t.ink.primary,
  font: `500 ${t.type.xs}/1.3 ${t.font.face}`,
  ...twoLines,
});

/* Cube */
export const cube = style({
  ...well,
  display: "flex",
  alignItems: "center",
  gap: "18px",
  padding: "16px 18px",
  background: stage.showcaseFallbackBg,
});
export const cubeStill = style({
  width: "104px",
  height: "104px",
  objectFit: "contain",
  flexShrink: 0,
});
export const cubeInfo = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
export const cubeName = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  overflowWrap: "anywhere",
});

/* Chat */
export const report = style({
  selectors: {
    "&&": {
      width: "auto",
      paddingInline: "12px",
      color: t.ink.muted,
      font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
    },
    "&&:hover": { color: t.ink.primary },
  },
});
export const readOnly = style({
  position: "relative",
  margin: 0,
  padding: "14px 18px",
  textAlign: "center",
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  selectors: { "&::before": hairline },
});
