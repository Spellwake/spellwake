import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const champagne = "#e2c489";
const champagneBright = "#f3dfb2";
const edge = t.glass.border;
const edgeSoft = t.glass.divider;
const phone = ':root[data-device="phone"] &';

export const page = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 32px`,
  overflowY: "auto",
  overscrollBehavior: "contain",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    [phone]: { padding: "18px 16px 130px", gap: "16px" },
  },
});

export const slotsStack = style({
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  width: "100%",
});

/* -------------------------------------------------------------------------- */
/* Active Milestone Track Card                                                */
/* -------------------------------------------------------------------------- */

export const trackCard = style({
  position: "relative",
  overflow: "hidden",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  padding: "22px 28px 20px",
  borderRadius: "18px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow:
    "0 20px 48px rgba(0, 0, 0, 0.46), inset 0 1px 0 rgba(255, 255, 255, 0.08)",
  selectors: {
    [phone]: {
      padding: "18px 14px 16px",
      borderRadius: "16px",
    },
  },
});

export const trackBackdrop = style({
  position: "absolute",
  inset: 0,
  backgroundSize: "cover",
  backgroundPosition: "center 30%",
  opacity: 0.22,
  filter: "blur(1.5px) saturate(85%)",
  transform: "scale(1.04)",
  pointerEvents: "none",
  transition: "opacity 400ms ease",
});

export const trackVignette = style({
  position: "absolute",
  inset: 0,
  background:
    "radial-gradient(ellipse 68% 82% at 50% 48%, rgba(12, 13, 18, 0.28) 0%, rgba(12, 13, 18, 0.84) 72%, rgba(10, 11, 15, 0.94) 100%)",
  pointerEvents: "none",
});

export const trackGlowAccent = style({
  position: "absolute",
  inset: 0,
  background:
    "radial-gradient(ellipse 46% 52% at 50% 56%, rgba(226, 196, 137, 0.08) 0%, transparent 72%)",
  pointerEvents: "none",
});

export const trackHeader = style({
  position: "relative",
  zIndex: 3,
  display: "flex",
  alignItems: "flex-start",
  justifyContent: "space-between",
  gap: "16px",
  flexWrap: "wrap",
});

export const trackTitleStack = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
});

export const trackTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.display,
  fontWeight: 500,
  lineHeight: 1.15,
  color: shellTokens.ink,
  letterSpacing: "-0.01em",
  selectors: {
    [phone]: { fontSize: t.type.xl },
  },
});

export const trackStepCount = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  color: "#8f8b80",
  fontVariantNumeric: "tabular-nums",
});

export const trackHeaderEnd = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  flexShrink: 0,
});

export const abandonIconButton = style({
  appearance: "none",
  width: t.size.compactAction,
  height: t.size.compactAction,
  borderRadius: "999px",
  border: `1px solid ${edgeSoft}`,
  backgroundColor: t.glass.control,
  color: "#9a958a",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition:
    "color 150ms ease, border-color 150ms ease, background-color 150ms ease",
  selectors: {
    "&:hover": {
      color: "#f2c0bc",
      borderColor: "rgba(214, 110, 104, 0.38)",
      backgroundColor: "rgba(214, 110, 104, 0.14)",
    },
    "&:focus-visible": {
      outline: `2px solid ${champagne}`,
      outlineOffset: "2px",
    },
  },
});

/* -------------------------------------------------------------------------- */
/* Scrollable Winding Wave Path + Daily-Quest Astrolabe Medallions            */
/* -------------------------------------------------------------------------- */

export const pathFrame = style({
  position: "relative",
  zIndex: 2,
  width: "100%",
});

export const pathScroll = style({
  width: "100%",
  overflowX: "auto",
  overflowY: "hidden",
  scrollbarWidth: "none",
  selectors: {
    "&::-webkit-scrollbar": {
      display: "none",
    },
    '&[data-scrollable="true"]': {
      cursor: "grab",
      maskImage:
        "linear-gradient(90deg, transparent 0%, #000 32px, #000 calc(100% - 32px), transparent 100%)",
      WebkitMaskImage:
        "linear-gradient(90deg, transparent 0%, #000 32px, #000 calc(100% - 32px), transparent 100%)",
    },
    '&[data-scrollable="true"]:active': {
      cursor: "grabbing",
    },
  },
});

export const pathInner = style({
  position: "relative",
  height: "308px",
  minWidth: "100%",
  selectors: {
    [phone]: {
      height: "262px",
    },
  },
});

export const pathNavButton = style({
  position: "absolute",
  top: "50%",
  transform: "translateY(-50%)",
  zIndex: 5,
  width: t.size.compact,
  height: t.size.compact,
  padding: 0,
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: "#d4cfc4",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  boxShadow: "0 6px 18px rgba(0, 0, 0, 0.45)",
  transition: "color 150ms ease, border-color 150ms ease, opacity 150ms ease",
  selectors: {
    "&:hover": {
      color: champagneBright,
      borderColor: "rgba(226, 196, 137, 0.38)",
    },
    "&:focus-visible": {
      outline: `2px solid ${champagne}`,
      outlineOffset: "2px",
    },
  },
});

export const pathNavPrev = style({
  left: "4px",
});

export const pathNavNext = style({
  right: "4px",
});

export const pathSvg = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  overflow: "visible",
  pointerEvents: "none",
});

export const particleCanvas = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  pointerEvents: "none",
});

/**
 * Anchored directly on the smooth curve center `(x_i, y_i)`.
 */
export const nodeCenterAnchor = style({
  position: "absolute",
  transform: "translate(-50%, -50%)",
  zIndex: 3,
});

export const coinIcon = style({
  width: "16px",
  height: "16px",
  flexShrink: 0,
  display: "block",
  objectFit: "contain",
});

/* -------------------------------------------------------------------------- */
/* Open Slot Dashed Outline ("Start a Milestone")                             */
/* -------------------------------------------------------------------------- */

export const openSlotDashed = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  textAlign: "center",
  gap: "6px",
  width: "min(420px, 100%)",
  marginInline: "auto",
  padding: "22px 28px 24px",
  borderRadius: "16px",
  border: "1.5px dashed rgba(255, 255, 255, 0.18)",
  backgroundColor: t.glass.recessed,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  boxShadow: "0 12px 30px rgba(0, 0, 0, 0.30)",
  cursor: "pointer",
  transition:
    "border-color 180ms ease, background-color 180ms ease, box-shadow 180ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(226, 196, 137, 0.42)",
      backgroundColor: t.glass.control,
      boxShadow: "0 14px 34px rgba(0, 0, 0, 0.42)",
    },
    "&:disabled": {
      cursor: "default",
      opacity: 0.62,
    },
    "&:focus-visible": {
      outline: `2px solid ${champagne}`,
      outlineOffset: "3px",
    },
    [phone]: {
      padding: "20px 18px",
    },
  },
});

export const openSlotTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.xl,
  fontWeight: 500,
  lineHeight: 1.2,
  color: shellTokens.ink,
});

export const openSlotSubtitle = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  color: "#9f9a8e",
  lineHeight: 1.4,
});

export const openSlotAction = style({
  marginTop: "8px",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: t.size.compact,
  border: "1px solid rgba(255, 250, 236, 0.45)",
  borderRadius: "999px",
  padding: "0 30px",
  backgroundColor: "#efe7d6",
  color: "#15130f",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1.2,
  boxShadow: "0 6px 18px rgba(0, 0, 0, 0.34)",
  transition:
    "background-color 150ms ease, transform 150ms ease, box-shadow 150ms ease",
  selectors: {
    [`${openSlotDashed}:hover:not(:disabled) &`]: {
      backgroundColor: "#f7f1e3",
      boxShadow: "0 8px 22px rgba(226, 196, 137, 0.24)",
    },
    [`${openSlotDashed}:disabled &`]: {
      opacity: 0.45,
    },
  },
});

/* -------------------------------------------------------------------------- */
/* Daily Milestone Picker Modal (Mystery Cards — Zero Dividers)               */
/* -------------------------------------------------------------------------- */

export const pickerDialog = style({
  width: "min(940px, 94vw)",
});

export const pickerShell = style({
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: "26px 28px 20px",
  selectors: {
    [phone]: {
      padding: "22px 16px 18px",
      gap: "16px",
    },
  },
});

export const pickerHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  paddingRight: "36px",
  flexWrap: "wrap",
});

export const pickerTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.display,
  fontWeight: 500,
  lineHeight: 1.15,
  color: shellTokens.ink,
});

export const offersStage = style({
  position: "relative",
});

export const offersGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "14px",
  "@media": {
    "(max-width: 820px)": {
      gridTemplateColumns: "1fr",
    },
  },
});

export const cooldownOverlay = style({
  position: "absolute",
  inset: 0,
  zIndex: 4,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "20px",
  borderRadius: t.radius.lg,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
});

export const cooldownOverlayCard = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "14px",
  padding: "24px 32px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.elevated,
  boxShadow: t.shadow.panel,
  textAlign: "center",
});

export const cooldownOverlayTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.xl,
  fontWeight: 500,
  lineHeight: 1.2,
  color: t.ink.primary,
});

export const offerCard = style({
  position: "relative",
  overflow: "hidden",
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  gap: "18px",
  padding: "20px",
  borderRadius: "16px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.panel,
  boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.06)",
  transition: "border-color 180ms ease, transform 180ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(226, 196, 137, 0.34)",
      transform: "translateY(-2px)",
    },
    '&[data-consumed="true"]': {
      opacity: 0.48,
      transform: "none",
      borderColor: edgeSoft,
    },
  },
});

export const offerArtWash = style({
  position: "absolute",
  inset: 0,
  backgroundSize: "cover",
  backgroundPosition: "center 25%",
  opacity: 0.24,
  filter: "blur(1px) saturate(85%)",
  pointerEvents: "none",
});

export const offerArtFade = style({
  position: "absolute",
  inset: 0,
  background:
    "linear-gradient(180deg, rgba(12, 13, 18, 0.40) 0%, rgba(12, 13, 18, 0.88) 58%, rgba(12, 13, 18, 0.98) 100%)",
  pointerEvents: "none",
});

export const offerBody = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "14px",
});

export const offerTopRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const offerCrest = style({
  width: "44px",
  height: "44px",
  borderRadius: "999px",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  background:
    "radial-gradient(circle at 34% 26%, #f4dfad 0%, #c6a15c 62%, #8e6c32 100%)",
  border: "1.5px solid rgba(255, 240, 202, 0.65)",
  color: "#1e170d",
  boxShadow: "0 4px 14px rgba(0, 0, 0, 0.4)",
  flexShrink: 0,
});

export const offerDuration = style({
  display: "inline-flex",
  alignItems: "center",
  minHeight: "30px",
  padding: "0 12px",
  borderRadius: "999px",
  border: `1px solid ${edgeSoft}`,
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  color: "#c8c2b4",
  fontVariantNumeric: "tabular-nums",
});

export const offerTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.xl,
  fontWeight: 500,
  lineHeight: 1.2,
  color: shellTokens.ink,
});

export const offerMetaChamber = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "12px 14px",
  borderRadius: "12px",
  backgroundColor: t.glass.recessed,
  border: `1px solid ${edgeSoft}`,
});

export const offerMetaRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  color: "#b8b3a6",
  fontVariantNumeric: "tabular-nums",
});

export const offerMetaValue = style({
  color: shellTokens.ink,
  fontWeight: 600,
});

export const offerRewardValue = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  color: champagneBright,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});

export const offerFooter = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const startButton = style({
  appearance: "none",
  width: "100%",
  minHeight: t.size.compact,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  padding: "0 18px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 250, 236, 0.45)",
  backgroundColor: "#efe7d6",
  color: "#15130f",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  transition: "background-color 150ms ease, transform 150ms ease",
  selectors: {
    '&:hover:not(:disabled):not([data-starting="true"])': {
      backgroundColor: "#f8f2e4",
    },
    '&[data-starting="true"]': {
      opacity: 0.82,
      cursor: "progress",
    },
    "&:disabled": {
      backgroundColor: "rgba(255, 255, 255, 0.08)",
      borderColor: edgeSoft,
      color: "#8f8b80",
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${champagne}`,
      outlineOffset: "2px",
    },
  },
});
