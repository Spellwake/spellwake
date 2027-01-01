import { keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import {
  HAIRLINE_CUT_X,
  HAIRLINE_CUT_Y,
} from "../../components/stage/split-stage.css";

const ONE_COL = "cards (inline-size < 42rem)";

const glass = t.glass.panel;
const glassHover = "rgba(19, 21, 27, 0.88)";
const edge = t.glass.border;
const edgeHover = "rgba(255, 255, 255, 0.24)";
const ivory = "#efe9d8";
const ivoryEdge = "rgba(239, 233, 216, 0.62)";
const champagne = "#e7cf9f";
const muted = "#a8a296";
const rule = t.glass.divider;

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* --------------------------------------------------------------------------
 * Header + Live NumberFlow Season Countdown
 * -------------------------------------------------------------------------- */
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
  fontFamily: shellTokens.serif,
  fontSize: t.type.display,
  fontWeight: 500,
  lineHeight: 1.15,
  color: "#f6f2e9",
  letterSpacing: "-0.01em",
});

export const headerRight = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
});

export const seasonPeakPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  height: "48px",
  padding: "0 18px",
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  color: ivory,
  fontVariantNumeric: "tabular-nums",
});

export const seasonPeakLabel = style({
  color: muted,
  fontWeight: 500,
});

export const countdownPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  height: "48px",
  padding: "0 20px",
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  fontFamily: t.font.face,
  fontVariantNumeric: "tabular-nums",
});

export const countdownLabel = style({
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: muted,
});

export const countdownUnits = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "7px",
  fontSize: t.type.lg,
  fontWeight: 600,
  color: "#f6f2e9",
});

export const countdownUnit = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "2px",
});

export const countdownSuffix = style({
  fontSize: t.type.xs,
  fontWeight: 500,
  color: muted,
});

export const countdownSep = style({
  color: "rgba(255, 255, 255, 0.24)",
  fontWeight: 400,
});

/* --------------------------------------------------------------------------
 * 3-Wide Format Showcase Grid (Crisp 3D reactive seals, zero CSS blur)
 * -------------------------------------------------------------------------- */
export const formatGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "18px",
  alignContent: "start",
  padding: "2px 2px 16px",
  "@container": {
    [ONE_COL]: { gridTemplateColumns: "minmax(0, 1fr)" },
  },
});

export const formatCard = style({
  appearance: "none",
  position: "relative",
  display: "flex",
  flexDirection: "column",
  padding: "12px",
  borderRadius: "18px",
  border: `1px solid ${edge}`,
  backgroundColor: glass,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  color: "#f4efe4",
  textAlign: "left",
  cursor: "pointer",
  overflow: "hidden",
  selectors: {
    "&:focus-visible": focus,
    '&[aria-pressed="true"]': {
      borderColor: ivoryEdge,
      backgroundColor: "rgba(22, 24, 32, 0.90)",
      boxShadow:
        "0 18px 42px rgba(0, 0, 0, 0.52), inset 0 1px 0 rgba(239, 233, 216, 0.16)",
    },
    '&[data-unranked="true"]': {
      backgroundColor: "rgba(12, 13, 18, 0.62)",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover": {
          borderColor: edgeHover,
          backgroundColor: glassHover,
        },
        '&[aria-pressed="true"]:hover': {
          borderColor: ivoryEdge,
        },
      },
    },
    "(prefers-reduced-motion: no-preference)": {
      transition:
        "border-color 160ms ease, background-color 160ms ease, box-shadow 160ms ease",
    },
  },
});

export const formatCardStage = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: "238px",
  padding: "24px 8px 10px",
  borderRadius: "12px",
  border: `1px solid rgba(255, 255, 255, 0.06)`,
  background:
    "radial-gradient(ellipse 80% 70% at 50% 48%, rgba(255, 255, 255, 0.045), rgba(8, 9, 13, 0.84) 76%)",
  overflow: "hidden",
  selectors: {
    '&[data-tier="bronze"]': {
      background:
        "radial-gradient(ellipse 74% 68% at 50% 52%, rgba(205, 133, 74, 0.22), rgba(8, 9, 13, 0.86) 74%)",
    },
    '&[data-tier="silver"]': {
      background:
        "radial-gradient(ellipse 74% 68% at 50% 52%, rgba(186, 202, 224, 0.20), rgba(8, 9, 13, 0.86) 74%)",
    },
    '&[data-tier="gold"]': {
      background:
        "radial-gradient(ellipse 74% 68% at 50% 52%, rgba(232, 188, 98, 0.24), rgba(8, 9, 13, 0.86) 74%)",
    },
    '&[data-tier="platinum"]': {
      background:
        "radial-gradient(ellipse 74% 68% at 50% 52%, rgba(114, 204, 186, 0.24), rgba(8, 9, 13, 0.86) 74%)",
    },
    '&[data-tier="diamond"]': {
      background:
        "radial-gradient(ellipse 74% 68% at 50% 52%, rgba(110, 178, 245, 0.26), rgba(8, 9, 13, 0.86) 74%)",
    },
    '&[data-tier="mythic"]': {
      background:
        "radial-gradient(ellipse 76% 70% at 50% 52%, rgba(214, 134, 242, 0.26), rgba(8, 9, 13, 0.86) 74%)",
    },
  },
});

/** Crisp non-scaled wrapper for the 3D seal (3D tilt + zoom happens natively inside WebGL). */
export const formatSealWrap = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  filter: "drop-shadow(0 16px 26px rgba(0, 0, 0, 0.55))",
});

export const ratingBadge = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "30px",
  padding: "0 12px",
  borderRadius: "999px",
  backgroundColor: "rgba(10, 11, 16, 0.76)",
  border: `1px solid rgba(255, 255, 255, 0.13)`,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  color: ivory,
  fontVariantNumeric: "tabular-nums",
});

export const formatBadge = style({
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "30px",
  padding: "0 12px",
  borderRadius: "999px",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  border: `1px solid ${edge}`,
  color: muted,
  backgroundColor: "rgba(10, 11, 16, 0.72)",
  selectors: {
    '&[data-tone="peak"]': {
      borderColor: "rgba(231, 207, 159, 0.52)",
      backgroundColor: "rgba(231, 207, 159, 0.16)",
      color: champagne,
    },
    '&[data-tone="limited"]': {
      borderColor: "rgba(144, 200, 255, 0.36)",
      backgroundColor: "rgba(110, 178, 245, 0.12)",
      color: "#a8d4ff",
    },
    '&[data-tone="qualified"]': {
      borderColor: "rgba(114, 204, 186, 0.45)",
      backgroundColor: "rgba(114, 204, 186, 0.14)",
      color: "#9ef2df",
    },
  },
});

export const tierPill = style({
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "30px",
  padding: "0 12px",
  borderRadius: "999px",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  border: `1px solid rgba(255, 255, 255, 0.12)`,
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  color: ivory,
  selectors: {
    '&[data-tier="bronze"]': {
      borderColor: "rgba(227, 166, 115, 0.38)",
      backgroundColor: "rgba(205, 133, 74, 0.14)",
      color: "#ebb485",
    },
    '&[data-tier="silver"]': {
      borderColor: "rgba(206, 218, 232, 0.36)",
      backgroundColor: "rgba(186, 202, 224, 0.12)",
      color: "#dce6f2",
    },
    '&[data-tier="gold"]': {
      borderColor: "rgba(240, 204, 124, 0.44)",
      backgroundColor: "rgba(232, 188, 98, 0.15)",
      color: "#f5d78c",
    },
    '&[data-tier="platinum"]': {
      borderColor: "rgba(142, 224, 207, 0.42)",
      backgroundColor: "rgba(114, 204, 186, 0.14)",
      color: "#9ef2df",
    },
    '&[data-tier="diamond"]': {
      borderColor: "rgba(144, 200, 255, 0.44)",
      backgroundColor: "rgba(110, 178, 245, 0.15)",
      color: "#a8d8ff",
    },
    '&[data-tier="mythic"]': {
      borderColor: "rgba(228, 166, 255, 0.46)",
      backgroundColor: "rgba(214, 134, 242, 0.16)",
      color: "#f0beff",
    },
    '&[data-tier="unranked"]': {
      borderColor: "rgba(255, 255, 255, 0.10)",
      backgroundColor: "rgba(255, 255, 255, 0.04)",
      color: muted,
      fontWeight: 500,
    },
  },
});

export const formatCardBody = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "11px",
  padding: "14px 6px 4px",
});

export const formatTitleRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const formatCardName = style({
  fontFamily: shellTokens.serif,
  fontSize: t.type.lg,
  fontWeight: 500,
  lineHeight: 1.15,
  color: "#f6f2e9",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

/* --------------------------------------------------------------------------
 * Animated Directional Push Progress Bars
 * -------------------------------------------------------------------------- */
const barPush = keyframes({
  "0%": { transform: "translateX(-120%)" },
  "100%": { transform: "translateX(220%)" },
});

export const ladderMeter = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const ladderTrack = style({
  display: "block",
  position: "relative",
  height: "7px",
  borderRadius: "999px",
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  overflow: "hidden",
});

export const ladderFill = style({
  display: "block",
  position: "relative",
  height: "100%",
  borderRadius: "999px",
  overflow: "hidden",
  background: "linear-gradient(90deg, #b89860, #f2d99b)",
  boxShadow: "0 0 12px rgba(231, 207, 159, 0.45)",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      insetBlock: 0,
      left: 0,
      width: "48%",
      background:
        "linear-gradient(90deg, transparent 0%, rgba(255, 255, 255, 0.58) 55%, transparent 100%)",
      transform: "translateX(-120%)",
    },
    '&[data-tier="bronze"]': {
      background: "linear-gradient(90deg, #8f4f24, #e8ad7a)",
      boxShadow: "0 0 12px rgba(205, 133, 74, 0.45)",
    },
    '&[data-tier="silver"]': {
      background: "linear-gradient(90deg, #7d90a6, #e4edf7)",
      boxShadow: "0 0 12px rgba(186, 202, 224, 0.45)",
    },
    '&[data-tier="gold"]': {
      background: "linear-gradient(90deg, #bc8528, #fae096)",
      boxShadow: "0 0 12px rgba(232, 188, 98, 0.50)",
    },
    '&[data-tier="platinum"]': {
      background: "linear-gradient(90deg, #358c7e, #a5f7e4)",
      boxShadow: "0 0 12px rgba(114, 204, 186, 0.52)",
    },
    '&[data-tier="diamond"]': {
      background: "linear-gradient(90deg, #3778cc, #b0dcff)",
      boxShadow: "0 0 12px rgba(110, 178, 245, 0.55)",
    },
    '&[data-tier="mythic"]': {
      background: "linear-gradient(90deg, #9b48cc, #f5c7ff)",
      boxShadow: "0 0 14px rgba(214, 134, 242, 0.60)",
    },
    '&[data-tier="unranked"]': {
      background: "rgba(255, 255, 255, 0.24)",
      boxShadow: "none",
    },
    '&[data-tier="unranked"]::after': {
      display: "none",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: "width 380ms cubic-bezier(0.22, 1, 0.36, 1)",
      selectors: {
        "&::after": {
          animation: `${barPush} 2.4s cubic-bezier(0.4, 0, 0.2, 1) infinite`,
        },
      },
    },
  },
});

export const ladderMetaRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: muted,
  fontVariantNumeric: "tabular-nums",
});

export const formatCardFoot = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  paddingTop: "10px",
  marginTop: "auto",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  color: muted,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: HAIRLINE_CUT_X,
      pointerEvents: "none",
    },
  },
});

export const formatCardReward = style({
  display: "inline-flex",
  alignItems: "center",
  color: ivory,
  fontWeight: 600,
  selectors: {
    '&[data-muted="true"]': {
      opacity: 0.58,
      fontWeight: 500,
    },
  },
});

/* --------------------------------------------------------------------------
 * Inspector (Zero clipping, Elevated Ladder & Simplified Reward Card)
 * -------------------------------------------------------------------------- */
export const inspectorSealStage = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: "312px",
  padding: "12px 0",
  overflow: "visible",
  selectors: {
    '&[data-tier="bronze"]': {
      background:
        "radial-gradient(ellipse 56% 50% at 50% 50%, rgba(205, 133, 74, 0.24), transparent 64%)",
    },
    '&[data-tier="silver"]': {
      background:
        "radial-gradient(ellipse 56% 50% at 50% 50%, rgba(186, 202, 224, 0.22), transparent 64%)",
    },
    '&[data-tier="gold"]': {
      background:
        "radial-gradient(ellipse 56% 50% at 50% 50%, rgba(232, 188, 98, 0.26), transparent 64%)",
    },
    '&[data-tier="platinum"]': {
      background:
        "radial-gradient(ellipse 56% 50% at 50% 50%, rgba(114, 204, 186, 0.26), transparent 64%)",
    },
    '&[data-tier="diamond"]': {
      background:
        "radial-gradient(ellipse 56% 50% at 50% 50%, rgba(110, 178, 245, 0.28), transparent 64%)",
    },
    '&[data-tier="mythic"]': {
      background:
        "radial-gradient(ellipse 56% 50% at 50% 50%, rgba(214, 134, 242, 0.30), transparent 64%)",
    },
  },
});

export const inspectorBadgeRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px",
  marginTop: "6px",
});

export const unplayedCard = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  textAlign: "center",
  gap: "14px",
  padding: "22px 20px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});

export const unplayedCopy = style({
  margin: 0,
  maxWidth: "28ch",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  lineHeight: 1.45,
  color: t.ink.muted,
  textWrap: "balance",
});

export const inspectorActionRow = style({
  display: "flex",
  justifyContent: "center",
});

export const journeyEndpoints = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const journeyDelta = style({
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  color: ivory,
  fontVariantNumeric: "tabular-nums",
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
  height: "32px",
  borderRadius: "7px",
  border: `1px solid rgba(255, 255, 255, 0.08)`,
  backgroundColor: "rgba(255, 255, 255, 0.025)",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  color: "rgba(168, 162, 150, 0.45)",
  selectors: {
    '&[data-state="passed"]': {
      borderColor: "rgba(239, 233, 216, 0.20)",
      backgroundColor: "rgba(239, 233, 216, 0.07)",
      color: ivory,
    },
    '&[data-state="current"]': {
      borderColor: "rgba(231, 207, 159, 0.65)",
      backgroundColor: "rgba(231, 207, 159, 0.16)",
      color: "#fbf7ec",
      boxShadow: "0 0 12px rgba(231, 207, 159, 0.18)",
    },
  },
});

const cutHorizontal = HAIRLINE_CUT_X;
const cutVertical = HAIRLINE_CUT_Y;

export const ladderMetaStrip = style({
  position: "relative",
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  paddingTop: "12px",
  fontFamily: t.font.face,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: cutHorizontal,
      pointerEvents: "none",
    },
  },
});

export const ladderMetaCell = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
  selectors: {
    "&:nth-child(2)": {
      paddingLeft: "14px",
    },
    "&:nth-child(2)::before": {
      content: '""',
      position: "absolute",
      top: "2px",
      bottom: "2px",
      left: 0,
      width: "1px",
      background: cutVertical,
      pointerEvents: "none",
    },
  },
});

export const ladderMetaLabel = style({
  fontSize: t.type.xs,
  fontWeight: 500,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: muted,
});

export const ladderMetaStrong = style({
  fontSize: t.type.sm,
  fontWeight: 600,
  color: ivory,
  selectors: {
    '&[data-accent="true"]': {
      color: champagne,
    },
    '&[data-muted="true"]': {
      color: muted,
      fontWeight: 500,
    },
  },
});

export const rewardCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "16px",
  borderRadius: "14px",
  border: `1px solid rgba(255, 255, 255, 0.10)`,
  background:
    "linear-gradient(180deg, rgba(231, 207, 159, 0.06) 0%, rgba(12, 13, 18, 0.62) 100%)",
  selectors: {
    '&[data-qualified="true"]': {
      borderColor: "rgba(231, 207, 159, 0.28)",
      background:
        "linear-gradient(180deg, rgba(231, 207, 159, 0.10) 0%, rgba(12, 13, 18, 0.68) 100%)",
    },
  },
});

export const rewardHeroRow = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "12px",
  fontSize: t.type.display,
  fontWeight: 600,
  letterSpacing: "-0.01em",
  color: "#fbf7ec",
  fontVariantNumeric: "tabular-nums",
});

export const rewardQualRatio = style({
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  color: muted,
  fontVariantNumeric: "tabular-nums",
});

export const qualTrack = style({
  position: "relative",
  height: "4px",
  borderRadius: "999px",
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  overflow: "hidden",
});

export const qualFill = style({
  height: "100%",
  borderRadius: "999px",
  background: `linear-gradient(90deg, rgba(231, 207, 159, 0.65) 0%, ${champagne} 100%)`,
  transition: "width 280ms cubic-bezier(0.22, 1, 0.36, 1)",
});

export const rewardCosmeticPill = style({
  display: "inline-flex",
  alignItems: "center",
  height: "30px",
  padding: "0 12px",
  borderRadius: "999px",
  border: `1px solid rgba(231, 207, 159, 0.34)`,
  backgroundColor: "rgba(231, 207, 159, 0.10)",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  color: champagne,
});

export const rewardSplitRow = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "8px",
});

export const rewardSplitChip = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "4px",
  minWidth: 0,
  padding: "8px 12px",
  borderRadius: "10px",
  border: `1px solid ${rule}`,
  backgroundColor: "rgba(255, 255, 255, 0.03)",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  whiteSpace: "nowrap",
  color: muted,
});

export const rewardSplitVal = style({
  display: "inline-flex",
  alignItems: "center",
  fontSize: t.type.sm,
  fontWeight: 600,
  color: ivory,
});

export const qualBlock = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  paddingTop: "12px",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: cutHorizontal,
      pointerEvents: "none",
    },
  },
});

export const qualHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: muted,
  fontVariantNumeric: "tabular-nums",
});

export const qualValue = style({
  color: ivory,
  fontWeight: 600,
});

export const nextMilestoneRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  paddingTop: "12px",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  color: muted,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: cutHorizontal,
      pointerEvents: "none",
    },
  },
});

export const nextMilestoneRight = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  color: ivory,
  fontWeight: 600,
});

/* --------------------------------------------------------------------------
 * Skeletons
 * -------------------------------------------------------------------------- */
const shimmer = keyframes({
  "0%": { transform: "translateX(-100%)" },
  "100%": { transform: "translateX(100%)" },
});

export const skeleton = style({
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  display: "block",
  height: "14px",
  borderRadius: "7px",
  background: "#ffffff0d",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      inset: 0,
      background:
        "linear-gradient(90deg, transparent 20%, #ffffff1f 50%, transparent 80%)",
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
  { width: "144px", height: "144px", borderRadius: "50%" },
]);

export const formatCardSkeleton = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "16px",
  borderRadius: "18px",
  border: `1px solid ${edge}`,
  backgroundColor: glass,
  minHeight: "320px",
});
