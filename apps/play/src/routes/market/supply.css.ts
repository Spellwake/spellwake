import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { stageEmpty } from "../../components/stage-empty.css";

/**
 * Market Supply: the vote banner, search and filters, and a gallery of product
 * tiles that narrows to two across, then one, by its own width. Tiles and the
 * inspector follow Market's two tones: the product in a dark chamber, its
 * stock and price on the smoked pane below.
 */
const TWO = "supply (inline-size < 52rem)";
const ONE = "supply (inline-size < 34rem)";
const phone = ':root[data-device="phone"] &';
const compact = ':root[data-shell="compact"] &';
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  containerName: "supply",
  containerType: "inline-size",
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  overflow: "hidden",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 0`,
  selectors: {
    [phone]: { padding: "18px 18px 0", gap: "14px" },
  },
});
export const galleryScroll = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  padding: "2px 4px 32px 2px",
  selectors: {
    [compact]: { paddingBottom: "130px" },
    [phone]: { paddingBottom: "140px" },
  },
});
globalStyle(`${galleryScroll}:has(> ${stageEmpty})`, {
  padding: 0,
  overflowY: "hidden",
});

export const banner = style({
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "auto minmax(0,1fr) auto",
  alignItems: "center",
  gap: "12px 22px",
  minHeight: "88px",
  padding: "16px 24px",
  border: `1px solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  backgroundColor: stage.showcaseBg,
  boxShadow: t.shadow.card,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      background: `radial-gradient(300px 140px at 48px 50%, ${tint(t.ink.gold, 18)} 0%, ${tint(t.ink.gold, 6)} 44%, transparent 74%)`,
      pointerEvents: "none",
      zIndex: 0,
    },
  },
  "@container": {
    [ONE]: {
      gridTemplateColumns: "auto minmax(0,1fr)",
      gap: "12px 16px",
      padding: "16px",
    },
  },
});
export const bannerBackdropArt = style({
  position: "absolute",
  top: 0,
  right: 0,
  bottom: 0,
  width: "62%",
  objectFit: "cover",
  objectPosition: "center 28%",
  opacity: 0,
  transition: "opacity 240ms ease",
  filter: "saturate(0.92) contrast(1.04)",
  maskImage:
    "linear-gradient(90deg, transparent 0%, rgba(0, 0, 0, 0.58) 34%, rgba(0, 0, 0, 0.96) 72%, rgba(0, 0, 0, 0.55) 100%)",
  WebkitMaskImage:
    "linear-gradient(90deg, transparent 0%, rgba(0, 0, 0, 0.58) 34%, rgba(0, 0, 0, 0.96) 72%, rgba(0, 0, 0, 0.55) 100%)",
  pointerEvents: "none",
  userSelect: "none",
  zIndex: 0,
  selectors: {
    '&[data-loaded="true"]': {
      opacity: 0.54,
    },
  },
  "@container": {
    [ONE]: {
      width: "100%",
      selectors: {
        '&[data-loaded="true"]': {
          opacity: 0.28,
        },
      },
    },
  },
});
export const bannerTrailCanvas = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  pointerEvents: "none",
  mixBlendMode: "screen",
  zIndex: 1,
});
export const bannerIconWrap = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  paddingRight: "22px",
  selectors: {
    "&::after": {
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
  "@container": {
    [ONE]: {
      paddingRight: 0,
      selectors: {
        "&::after": { display: "none" },
      },
    },
  },
});
export const bannerIconBadge = style({
  display: "grid",
  placeItems: "center",
  width: "50px",
  height: "50px",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.gold, 34)}`,
  background: `radial-gradient(circle at 50% 45%, ${tint(t.ink.gold, 16)}, ${stage.showcaseBg} 72%)`,
});
export const bannerIcon = style({
  width: "24px",
  height: "24px",
  color: t.ink.gold,
});
export const bannerCopy = style({
  position: "relative",
  zIndex: 2,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
});
export const bannerTitleRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px 12px",
  minWidth: 0,
});
export const bannerTitle = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.15 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
  "@container": { [ONE]: { fontSize: t.type.lg } },
});
export const bannerBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "5px 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.gold, 34)}`,
  backgroundColor: tint(t.ink.gold, 12),
  color: t.ink.goldBright,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1.1,
  whiteSpace: "nowrap",
});
export const bannerDetail = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 400,
  lineHeight: 1.25,
  color: t.ink.secondary,
  "@container": { [ONE]: { fontSize: t.type.xs } },
});
export const bannerAction = style({
  position: "relative",
  zIndex: 2,
  whiteSpace: "nowrap",
  "@container": { [ONE]: { gridColumn: "1 / -1", width: "100%", minWidth: 0 } },
});

export const toolbar = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
  margin: 0,
});
export const search = style({
  flex: "1 1 280px",
  minWidth: "220px",
  maxWidth: "440px",
  "@container": {
    [ONE]: { flex: "1 1 0", minWidth: "160px", maxWidth: "none" },
  },
});
globalStyle(`${search} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: t.radius.md,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.glass.border,
  boxShadow: "none",
});
globalStyle(`${search} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  boxShadow: "none",
});
export const filterControls = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
  marginLeft: "auto",
  "@container": {
    [TWO]: { marginLeft: 0 },
    [ONE]: { width: "100%" },
  },
});
export const filterSelect = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
  "@container": {
    [ONE]: { flex: "1 1 100%", width: "auto", minWidth: 0 },
  },
});
export const gallery = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "16px",
  "@container": {
    [ONE]: { gridTemplateColumns: "minmax(0, 1fr)", gap: "14px" },
  },
});
export const tileItem = style({
  display: "flex",
  minWidth: 0,
});
export const tile = style({
  appearance: "none",
  width: "100%",
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  padding: 0,
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.controlsBg,
  boxShadow: t.shadow.card,
  cursor: "pointer",
  textAlign: "left",
  font: "inherit",
  color: t.ink.primary,
  overflow: "hidden",
  selectors: {
    "&:focus-visible": focus,
    '&[data-selected="true"]': {
      borderColor: tint(t.ink.ivory, 72),
      boxShadow: `inset 0 0 0 1px ${tint(t.ink.ivory, 24)}, ${t.shadow.card}`,
    },
    '&[data-sold-out="true"]': {
      backgroundColor: stage.showcaseBg,
      color: t.ink.quiet,
    },
    '&[data-kind="set"]': { cursor: "default" },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        'button&:hover:not([data-selected="true"])': {
          borderColor: tint(t.ink.ivory, 26),
        },
      },
    },
    [standardMotion]: {
      transition: "border-color 140ms ease, box-shadow 140ms ease",
    },
  },
});
export const stageBox = style({
  position: "relative",
  flexShrink: 0,
  width: "100%",
  aspectRatio: "4 / 3.05",
  padding: "18px 16px",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  overflow: "hidden",
  perspective: "780px",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      bottom: 0,
      left: "4px",
      right: "4px",
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});
export const stageMedia = style({
  width: "100%",
  height: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    "&:hover": { willChange: "transform" },
  },
});
export const copy = style({
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minWidth: 0,
  flex: 1,
  padding: "14px 18px 16px",
});
export const name = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});
export const product = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  lineHeight: 1.3,
  color: t.ink.muted,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  selectors: {
    '[data-sold-out="true"] &': { color: t.ink.quiet },
  },
});
export const remaining = style({
  margin: 0,
  flexShrink: 0,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.2,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  selectors: {
    '[data-sold-out="true"] &': { color: t.ink.quiet },
  },
});
export const footerRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  marginTop: "auto",
  paddingTop: "10px",
});
export const price = style({
  margin: 0,
  display: "inline-flex",
  alignItems: "center",
  fontFamily: t.font.face,
  fontSize: t.type.lg,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
});
export const setFallbackSymbol = style({
  width: "56px",
  height: "56px",
  display: "block",
  backgroundColor: t.ink.quiet,
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
});
export const setFallbackCode = style({
  font: `500 ${t.type.display}/1 ${t.font.display}`,
  color: t.ink.quiet,
  letterSpacing: "0.04em",
});

const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  display: "inline-block",
  flex: "none",
  width: "30px",
  height: "30px",
  borderRadius: "50%",
  border: `3px solid ${t.color.formEdge}`,
  borderTopColor: t.ink.ivory,
  "@media": { [standardMotion]: { animation: `${spin} 1s linear infinite` } },
});
export const appending = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  padding: "34px 0 0",
  font: `500 ${t.type.md}/1.2 ${t.font.face}`,
  color: t.ink.primary,
});
