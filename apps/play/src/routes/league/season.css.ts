import {
  createVar,
  fallbackVar,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import {
  feedbackTransition,
  settleTransition,
  standardMotion,
} from "@spellwake/ui/motion";
import { narrow, short } from "../../components/stage-dialog.css";

/** One card per row: the seal moves beside the standing instead of above it. */
const ONE_COL = "cards (inline-size < 42rem)";

const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* ── Rank metals ── */

const tierInk = createVar();
const tierMetal = createVar();
const metal = fallbackVar(tierMetal, t.ink.gold);

/** Names the metal for everything inside. Only the ladder's own colours live here. */
export const tierScope = style({
  selectors: {
    /* token-allow: rank metals match the painted ladder seals */
    '&[data-tier="bronze"]': {
      vars: { [tierInk]: "#ebb485", [tierMetal]: "#cd854a" },
    },
    '&[data-tier="silver"]': {
      vars: { [tierInk]: "#dce6f2", [tierMetal]: "#bacae0" },
    },
    '&[data-tier="gold"]': {
      vars: { [tierInk]: "#f5d78c", [tierMetal]: "#e8bc62" },
    },
    '&[data-tier="platinum"]': {
      vars: { [tierInk]: "#9ef2df", [tierMetal]: "#72ccba" },
    },
    '&[data-tier="diamond"]': {
      vars: { [tierInk]: "#a8d8ff", [tierMetal]: "#6eb2f5" },
    },
    '&[data-tier="mythic"]': {
      vars: { [tierInk]: "#f0beff", [tierMetal]: "#d686f2" },
    },
    '&[data-tier="unranked"]': {
      vars: { [tierInk]: t.ink.muted, [tierMetal]: "transparent" },
    },
  },
});

export const tierName = style({
  flexShrink: 0,
  color: fallbackVar(tierInk, t.ink.secondary),
  fontWeight: 600,
});

/* ── Header and live countdown ── */

export const seasonHeader = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px 20px",
});

export const seasonTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.15 ${t.font.display}`,
  letterSpacing: "-0.01em",
});

export const headerRight = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
});

const headerPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  height: "48px",
  padding: "0 20px",
  borderRadius: t.radius.pill,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.showcaseBg,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const seasonPeakPill = style([headerPill, {}]);
export const countdownPill = style([headerPill, {}]);

export const countdownUnits = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "7px",
  fontSize: t.type.md,
  fontWeight: 600,
  color: t.ink.primary,
});

export const countdownUnit = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "2px",
});

export const countdownSuffix = style({
  fontSize: t.type.xs,
  fontWeight: 500,
  color: t.ink.muted,
});

export const countdownSep = style({
  color: t.ink.quiet,
  fontWeight: 400,
});

/* ── Format cards: a dark chamber for the seal over its standing ── */

export const formatGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "18px",
  alignContent: "start",
  padding: "2px 2px 16px",
  "@container": {
    [ONE_COL]: { gridTemplateColumns: "minmax(0, 1fr)", gap: "12px" },
  },
});

const sideBySide = {
  display: "grid",
  gridTemplateColumns: "min(36%, 172px) minmax(0, 1fr)",
} as const;

const tierGlow = (width: number, height: number) =>
  `radial-gradient(ellipse ${width}% ${height}% at 50% 34%, ${tint(metal, 22)}, ${tint(metal, 6)} 54%, transparent 78%)`;

const cardFrame = {
  position: "relative",
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  padding: 0,
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.showcaseBg,
  background: `${tierGlow(76, 62)}, ${stage.showcaseFallbackBg}`,
  boxShadow: t.shadow.card,
  overflow: "hidden",
  "@container": { [ONE_COL]: sideBySide },
} as const;

export const formatCard = style({
  ...cardFrame,
  appearance: "none",
  color: t.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    '&[aria-pressed="true"]': { borderColor: t.color.focus },
  },
  "@media": {
    [short]: sideBySide,
    "(hover: hover)": {
      selectors: {
        '&:hover:not([aria-pressed="true"])': {
          borderColor: t.chrome.selectedBorder,
        },
      },
    },
    [standardMotion]: { transition: `border-color ${feedbackTransition}` },
  },
});

/** The slit that parts a chamber from the pane beside it on narrow/landscape cards. */
const slitBeside = {
  content: '""',
  position: "absolute",
  zIndex: 4,
  insetInline: "auto 0",
  insetBlock: "4px",
  width: "1px",
  height: "auto",
  background: dividerTokens.cutY,
  pointerEvents: "none",
} as const;

export const formatCardStage = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: 0,
  minHeight: "236px",
  padding: "18px 8px 14px",
  "@container": {
    [ONE_COL]: { minHeight: "150px", padding: "8px", "::after": slitBeside },
  },
  "@media": {
    [short]: { minHeight: "150px", padding: "8px", "::after": slitBeside },
  },
});

/** Tilt and zoom happen inside WebGL, so the wrapper itself never scales. */
export const formatSealWrap = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
});
const smallSeal = { width: "126px", height: "126px" };
globalStyle(`${formatSealWrap} > [data-seal]`, {
  "@container": { [ONE_COL]: smallSeal },
  "@media": { [short]: smallSeal },
});

export const formatCardBody = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
  padding: "16px 18px 14px",
  fontFamily: t.font.face,
  fontVariantNumeric: "tabular-nums",
});

export const formatTitleRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "4px 12px",
  fontSize: t.type.sm,
  lineHeight: 1.3,
});

export const formatCardName = style({
  minWidth: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  letterSpacing: "-0.005em",
  overflowWrap: "anywhere",
});

/* ── Ladder progress ── */

export const ladderMeter = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const ladderTrack = style({
  display: "block",
  height: "6px",
  borderRadius: t.radius.pill,
  backgroundColor: t.chrome.selected,
  overflow: "hidden",
});

export const ladderFill = style({
  display: "block",
  height: "100%",
  borderRadius: t.radius.pill,
  background: `linear-gradient(90deg, color-mix(in srgb, ${metal} 62%, ${stage.showcaseBg}), ${fallbackVar(tierInk, t.ink.goldBright)})`,
  "@media": {
    [standardMotion]: { transition: `width ${settleTransition}` },
    "(forced-colors: active)": { background: "Highlight" },
  },
});

export const ladderMetaRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1.3,
  color: t.ink.muted,
});

export const formatCardFoot = style([
  dividerTop,
  {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "10px",
    minHeight: "40px",
    paddingTop: "12px",
    marginTop: "auto",
    fontSize: t.type.sm,
    color: t.ink.muted,
  },
]);

export const formatCardReward = style({
  display: "inline-flex",
  alignItems: "center",
  selectors: { '&[data-muted="true"]': { opacity: 0.66 } },
});
globalStyle(`${formatCardReward} > span`, { fontSize: t.type.md });

/* ── Inspector ── */

/** The shared inspector frame, made opaque and split into two tones. */
export const inspector = style({
  selectors: {
    "&&": {
      borderColor: stage.shellBorder,
      borderRadius: stage.shellRadius,
      background: stage.controlsBg,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      boxShadow: t.shadow.panel,
    },
  },
});
globalStyle(`${inspector} > div:last-child`, {
  padding: 0,
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const pane = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  background: stage.showcaseFallbackBg,
});

export const paneShowcase = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
});

export const paneControls = style([
  dividerTop,
  {
    position: "relative",
    zIndex: 2,
    display: "flex",
    flexDirection: "column",
    gap: "24px",
    minWidth: 0,
    padding: "22px 24px 24px",
  },
]);

export const showcaseGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 14%",
  background: tierGlow(60, 56),
  pointerEvents: "none",
});

export const showcaseSeal = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  paddingTop: "18px",
  "@media": { [`${narrow}, ${short}`]: { paddingTop: "8px" } },
});
globalStyle(`${showcaseSeal} > [data-seal]`, {
  "@media": {
    [narrow]: { width: "220px", height: "220px" },
    [short]: { width: "min(56dvh, 230px)", height: "min(56dvh, 230px)" },
  },
});

export const identity = style({
  position: "relative",
  zIndex: 3,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  maxWidth: "100%",
  padding: "0 22px 22px",
  textAlign: "center",
  "@media": { [short]: { gap: "3px", paddingBottom: "12px" } },
});

export const identityName = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
  "@media": { [`${narrow}, ${short}`]: { fontSize: t.type.xl } },
});

export const identityDetail = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "2px 10px",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.4 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

export const unplayed = style({
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  paddingBlock: "4px",
  textAlign: "center",
});

export const unplayedCopy = style({
  margin: 0,
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  textWrap: "balance",
});

export const wideAction = style({ width: "100%" });

export const section = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
  fontFamily: t.font.face,
  fontVariantNumeric: "tabular-nums",
});

export const sectionHead = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "4px 12px",
});

// The split dialog floats its close button over this corner.
globalStyle(`${section}:first-child > ${sectionHead}`, {
  "@media": { [short]: { paddingInlineEnd: "48PX" } },
});

export const sectionTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
});

export const sectionNote = style({
  color: t.ink.muted,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.3,
});

export const divisionSteps = style({
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gap: "6px",
});

export const divisionStep = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  height: "34px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
  fontSize: t.type.xs,
  fontWeight: 600,
  color: t.ink.quiet,
  selectors: {
    '&[data-state="passed"]': {
      backgroundColor: t.chrome.hover,
      color: t.ink.secondary,
    },
    '&[data-state="current"]': {
      borderColor: tint(metal, 58),
      backgroundColor: tint(metal, 14),
      color: t.ink.primary,
    },
  },
});

/** Recessed card of labelled facts. */
export const ledger = style({
  margin: 0,
  padding: "2px 16px",
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
});

export const ledgerRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  minHeight: "46px",
  padding: "9px 0",
  color: t.ink.muted,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.3,
  selectors: {
    "& + &::before": {
      content: '""',
      position: "absolute",
      insetInline: 0,
      top: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});
globalStyle(`${ledgerRow} > dd`, {
  margin: 0,
  color: t.ink.primary,
  textAlign: "right",
});
globalStyle(`${ledgerRow} > dd > span`, { fontSize: t.type.md });
/** The coins at stake lead their card. */
export const ledgerLead = style({ minHeight: "60px" });
globalStyle(`${ledgerLead} > dd > span`, { fontSize: t.type.xl });

export const qualification = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  paddingBlock: "13px 15px",
});
export const qualificationHead = style({
  display: "flex",
  justifyContent: "space-between",
  gap: "12px",
  width: "100%",
});
export const qualificationLeft = style({ color: t.ink.primary });
export const qualificationTrack = style([ladderTrack, { width: "100%" }]);
export const qualificationFill = style({
  display: "block",
  height: "100%",
  borderRadius: t.radius.pill,
  background: t.ink.gold,
  "@media": {
    [standardMotion]: { transition: `width ${settleTransition}` },
  },
});

/* ── Loading ── */

const shimmer = keyframes({
  from: { transform: "translateX(-100%)" },
  to: { transform: "translateX(100%)" },
});

export const skeleton = style({
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  display: "block",
  width: "100%",
  height: "14px",
  borderRadius: t.radius.sm,
  background: t.chrome.hover,
  selectors: {
    '&[data-length="title"]': { width: "56%", height: "20px" },
    '&[data-length="meter"]': { height: "6px" },
    '&[data-length="short"]': { width: "42%" },
    "&::after": {
      content: '""',
      position: "absolute",
      inset: 0,
      background: `linear-gradient(90deg, transparent 20%, ${t.chrome.selected} 50%, transparent 80%)`,
      transform: "translateX(-100%)",
      pointerEvents: "none",
    },
  },
  "@media": {
    [standardMotion]: {
      selectors: {
        "&::after": { animation: `${shimmer} 1.6s linear infinite` },
      },
    },
  },
});

export const skeletonOrb = style([
  skeleton,
  { width: "min(144px, 76%)", height: "auto", aspectRatio: "1", borderRadius: "50%" },
]);

export const formatCardSkeleton = style({
  ...cardFrame,
  "@media": { [short]: sideBySide },
});

export const emptyGrid = style({ minHeight: "220px" });
