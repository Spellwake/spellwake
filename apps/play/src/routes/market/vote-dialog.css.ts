import { style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
} from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const champagne = "#e2c489";
const ivory = "#efe9d8";
const ivoryHover = "#f7f2e6";
const ivoryInk = "#111113";
const edge = "rgba(255, 255, 255, 0.11)";
const phone = ':root[data-device="phone"] &';

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const dialogWide = style({
  selectors: {
    "&&": {
      width: "min(1080px, calc(100vw - 40px))",
      maxWidth: "1080px",
    },
    [`${phone}&&`]: {
      width: "100%",
      maxWidth: "100%",
    },
  },
});

export const root = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  minHeight: 0,
  color: shellTokens.ink,
  fontFamily: t.font.face,
});

export const dropBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "5px 12px",
  borderRadius: t.radius.pill,
  border: "1px solid rgba(226, 196, 137, 0.34)",
  backgroundColor: "rgba(226, 196, 137, 0.12)",
  color: t.ink.goldBright,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1.1,
  whiteSpace: "nowrap",
});

export const searchWrap = style({
  position: "relative",
  width: "260px",
  marginLeft: "auto",
  selectors: {
    [phone]: { width: "100%", marginLeft: 0 },
  },
});

export const searchInput = style({
  width: "100%",
  height: "38px",
  padding: "0 14px 0 36px",
  borderRadius: t.radius.pill,
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.recessed,
  color: shellTokens.ink,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  lineHeight: 1,
  boxSizing: "border-box",
  selectors: {
    "&::placeholder": { color: t.ink.quiet },
    "&:focus-visible": focus,
  },
});

export const searchIcon = style({
  position: "absolute",
  left: "12px",
  top: "50%",
  transform: "translateY(-50%)",
  width: "15px",
  height: "15px",
  color: t.ink.quiet,
  pointerEvents: "none",
});

export const stepBar = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "10px",
  selectors: {
    [phone]: {
      gap: "8px",
    },
  },
});

export const stepTab = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  minHeight: "42px",
  padding: "8px 14px",
  borderRadius: t.radius.pill,
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(255, 255, 255, 0.03)",
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.1,
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(255, 255, 255, 0.22)",
      color: shellTokens.ink,
    },
    '&[aria-selected="true"]': {
      borderColor: "rgba(226, 196, 137, 0.64)",
      backgroundColor: "rgba(226, 196, 137, 0.13)",
      color: t.ink.primary,
      boxShadow: "inset 0 0 0 1px rgba(226, 196, 137, 0.16)",
    },
    "&:focus-visible": focus,
  },
  "@media": {
    "(max-width: 640px)": {
      fontSize: t.type.xs,
      gap: "6px",
      padding: "8px 10px",
    },
  },
});

export const stepNum = style({
  display: "inline-grid",
  placeItems: "center",
  width: "20px",
  height: "20px",
  borderRadius: t.radius.pill,
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  flexShrink: 0,
  selectors: {
    [`${stepTab}[aria-selected="true"] &`]: {
      backgroundColor: champagne,
      color: ivoryInk,
    },
    '&[data-complete="true"]': {
      backgroundColor: champagne,
      color: ivoryInk,
    },
  },
});

export const stepCount = style({
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  selectors: {
    [`${stepTab}[aria-selected="true"] &`]: {
      color: t.ink.goldBright,
    },
  },
});

export const gridScroll = style({
  display: "flex",
  flexDirection: "column",
  maxHeight: "min(430px, 48dvh)",
  overflowY: "auto",
  overscrollBehavior: "contain",
  padding: "2px 4px 4px 0",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
});

export const grid = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gap: "14px",
  "@media": {
    "(max-width: 980px)": { gridTemplateColumns: "repeat(3, minmax(0, 1fr))" },
    "(max-width: 680px)": { gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: "10px" },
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
  padding: "12px 13px",
  borderRadius: t.radius.md,
  border: `1px solid ${edge}`,
  backgroundColor: "#10141c", /* token-allow: art card canvas behind set artwork */
  backgroundImage:
    "radial-gradient(120% 90% at 50% 20%, rgba(36, 44, 62, 0.55) 0%, rgba(12, 15, 22, 0.94) 100%)",
  color: shellTokens.ink,
  textAlign: "left",
  cursor: "pointer",
  overflow: "hidden",
  isolation: "isolate",
  transition: "border-color 150ms ease, box-shadow 150ms ease, opacity 150ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(226, 196, 137, 0.42)",
    },
    '&[aria-checked="true"]': {
      borderColor: champagne,
      boxShadow:
        "0 0 0 1px rgba(226, 196, 137, 0.44), 0 10px 26px rgba(0, 0, 0, 0.46)",
    },
    "&:disabled": {
      opacity: 0.44,
      cursor: "default",
    },
    "&:focus-visible": focus,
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
  transition: "opacity 260ms ease",
  zIndex: 0,
  pointerEvents: "none",
  selectors: {
    '&[data-loaded="true"]': {
      opacity: 0.86,
    },
  },
});

export const cardScrim = style({
  position: "absolute",
  inset: 0,
  background:
    "linear-gradient(180deg, rgba(10, 13, 19, 0.14) 0%, rgba(10, 13, 19, 0.48) 50%, rgba(10, 13, 19, 0.94) 100%)",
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
  width: "24px",
  height: "24px",
  borderRadius: t.radius.pill,
  border: "1.5px solid rgba(255, 255, 255, 0.28)",
  backgroundColor: t.glass.control,
  color: "transparent",
  transition: "background-color 140ms ease, border-color 140ms ease, color 140ms ease",
  selectors: {
    [`${card}[aria-checked="true"] &`]: {
      borderColor: champagne,
      backgroundColor: champagne,
      color: ivoryInk,
      boxShadow: t.shadow.card,
    },
  },
});

export const cardFooter = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const cardName = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 600,
  lineHeight: 1.2,
  color: t.ink.primary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const cardMeta = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1.15,
  color: t.ink.secondary,
  letterSpacing: "0.02em",
});

export const cardSymbol = style({
  width: "14px",
  height: "14px",
  flexShrink: 0,
  display: "inline-block",
  backgroundColor: "#e8e2d4",
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
  selectors: {
    [`${card}[aria-checked="true"] &`]: {
      backgroundColor: champagne,
    },
  },
});

export const emptyText = style({
  flex: 1,
  minHeight: "240px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  margin: 0,
  padding: "24px 16px",
  textAlign: "center",
  fontSize: t.type.sm,
  color: t.ink.muted,
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

export const dock = style([
  dividerTop,
  {
    flexShrink: 0,
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "16px",
    paddingTop: "14px",
    flexWrap: "wrap",
    selectors: {
      [phone]: { paddingTop: "12px", gap: "12px" },
    },
  },
]);

export const dockGroups = style({
  display: "flex",
  alignItems: "center",
  gap: "16px",
  flexWrap: "wrap",
  minWidth: 0,
});

export const dockGroup = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  selectors: {
    "&:not(:first-child)": {
      paddingLeft: "16px",
    },
    "&:not(:first-child)::before": {
      content: '""',
      position: "absolute",
      top: "2px",
      bottom: "2px",
      left: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    "(max-width: 720px)": {
      selectors: {
        "&:not(:first-child)": {
          paddingLeft: 0,
        },
        "&:not(:first-child)::before": {
          display: "none",
        },
      },
    },
  },
});

export const dockLabel = style({
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.1em",
  textTransform: "uppercase",
  color: t.ink.quiet,
  lineHeight: 1,
});

export const dockSlots = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
});

export const filledSlot = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  height: "30px",
  padding: "0 9px",
  borderRadius: t.radius.pill,
  border: "1px solid rgba(226, 196, 137, 0.55)",
  backgroundColor: "rgba(226, 196, 137, 0.22)",
  color: t.ink.goldBright,
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  cursor: "pointer",
  transition: "background-color 120ms ease, border-color 120ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: "rgba(226, 196, 137, 0.34)",
      borderColor: champagne,
    },
    "&:disabled": { opacity: 0.6, cursor: "default" },
    "&:focus-visible": focus,
  },
});

export const crucibleSlot = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  height: "30px",
  padding: "0 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  color: t.ink.primary,
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  whiteSpace: "nowrap",
});

export const slotSymbol = style({
  width: "13px",
  height: "13px",
  flexShrink: 0,
  display: "inline-block",
  backgroundColor: champagne,
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
});

export const emptySlot = style({
  appearance: "none",
  display: "inline-grid",
  placeItems: "center",
  width: "46px",
  height: "30px",
  borderRadius: t.radius.pill,
  border: "1px dashed rgba(255, 255, 255, 0.18)",
  backgroundColor: "rgba(255, 255, 255, 0.02)",
  color: t.ink.quiet,
  fontSize: t.type.sm,
  lineHeight: 1,
  cursor: "pointer",
  transition: "border-color 120ms ease, color 120ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(226, 196, 137, 0.52)",
      color: champagne,
    },
    "&:focus-visible": focus,
  },
});

export const saveBtn = style({
  appearance: "none",
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minHeight: "44px",
  padding: "0 24px",
  borderRadius: t.radius.pill,
  border: `1px solid ${ivory}`,
  backgroundColor: ivory,
  color: ivoryInk,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 600,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  boxShadow: t.shadow.card,
  transition: "background-color 140ms ease, border-color 140ms ease, opacity 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: ivoryHover,
      borderColor: ivoryHover,
    },
    "&:disabled": { opacity: 0.42, cursor: "default" },
    "&:focus-visible": focus,
    [phone]: { width: "100%" },
  },
});

export const quietState = style({
  minHeight: "260px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "12px",
  padding: "24px",
  textAlign: "center",
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

export const quietTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.xl,
  fontWeight: 500,
  color: shellTokens.ink,
});

export const quietBody = style({
  margin: 0,
  fontSize: t.type.sm,
  color: t.ink.secondary,
});

export const resultsWrap = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  maxHeight: "min(680px, 76dvh)",
  overflowY: "auto",
  overscrollBehavior: "contain",
  padding: "2px 4px 4px 0",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
});

export const resultsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
});

export const resultsIncludedSection = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: "10px",
    paddingTop: "16px",
  },
]);

export const resultsSectionLabel = style({
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.1em",
  textTransform: "uppercase",
  color: t.ink.quiet,
  lineHeight: 1,
});

export const resultsGrid = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "12px",
  "@media": {
    "(max-width: 900px)": { gridTemplateColumns: "repeat(2, minmax(0, 1fr))" },
    "(max-width: 600px)": { gridTemplateColumns: "minmax(0, 1fr)", gap: "10px" },
  },
});

export const resultCard = style({
  position: "relative",
  minWidth: 0,
  aspectRatio: "16 / 7.2",
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  padding: "11px 13px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: "#10141c", /* token-allow: art card canvas behind set artwork */
  backgroundImage:
    "radial-gradient(120% 90% at 50% 20%, rgba(36, 44, 62, 0.55) 0%, rgba(12, 15, 22, 0.94) 100%)",
  overflow: "hidden",
  isolation: "isolate",
});

export const resultCardTop = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const resultBucketTag = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "3px 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1.1,
  whiteSpace: "nowrap",
});

export const resultVotes = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "3px 8px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.control,
  color: t.ink.goldBright,
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.1,
  whiteSpace: "nowrap",
});

export const resultCardFooter = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
});

export const resultCardName = style({
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1.2,
  color: t.ink.primary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const resultCardMetaRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  minWidth: 0,
});

export const resultPacks = style({
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  whiteSpace: "nowrap",
});
