import {
  createGlobalTheme,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";

import {
  standardMotion,
  feedbackTransition,
} from "./control-motion";
import { dividerTokens } from "./divider-tokens";

export { dividerTokens };

/**
 * Unified Obsidian Glass & Sculpted Gold control tokens for @spellwake/ui.
 *
 * Calibrated for Spellwake's design-pixel scale (apps/play maps px -> rem at
 * ~0.77x on 1440px desktop), keeping every button, input, and label generous
 * and crisp rather than cramped. Consolidated to exactly 3 font families:
 * Lora (display), Plus Jakarta Sans (UI), and IBM Plex Mono (numeric/keycaps).
 */
export const controlTokens = createGlobalTheme(":root", {
  color: {
    ink: "#f6f2e8",
    muted: "#aca69a",
    hint: "#858077",
    gold: "#e2c489",
    edge: "rgba(255, 255, 255, 0.11)",
    fieldEdge: "rgba(255, 255, 255, 0.12)",
    formEdge: "rgba(255, 255, 255, 0.14)",
    goldEdge: "rgba(239, 233, 216, 0.42)",
    field: "rgba(10, 12, 18, 0.76)",
    surface: "rgba(255, 255, 255, 0.05)",
    emphasis: "rgba(239, 233, 216, 0.12)",
    menu: "rgba(12, 13, 18, 0.96)",
    highlight: "rgba(255, 255, 255, 0.07)",
    hover: "rgba(255, 255, 255, 0.10)",
    focus: "rgba(239, 233, 216, 0.72)",
    headerEdge: "rgba(255, 255, 255, 0.12)",
    headerFill: "rgba(14, 15, 20, 0.84)",
    headerField: "rgba(12, 13, 18, 0.76)",
    primaryFill: "#efe9d8",
  },
  font: {
    face: '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif',
    display: '"Lora", Georgia, serif',
    mono: '"IBM Plex Mono", ui-monospace, monospace',
    size: "19px",
    small: "17px",
    hint: "15px",
  },
  size: {
    control: "50px",
    compact: "44px",
    compactAction: "40px",
    radius: "10px",
    icon: "20px",
    row: "44px",
    toolbarSelectSm: "216px",
    toolbarSelectMd: "248px",
    toolbarSelectLg: "296px",
    toolbarAction: "240px",
  },
  space: { xs: "6px", sm: "10px", md: "16px", lg: "22px", xl: "28px" },
  preference: {
    fill: "#efe9d8",
    rail: "rgba(255, 255, 255, 0.14)",
    cropRail: "rgba(255, 255, 255, 0.14)",
    thumb: "#f6f2e8",
    thumbEdge: "rgba(255, 255, 255, 0.85)",
    on: "#efe9d8",
    off: "rgba(255, 255, 255, 0.14)",
    offThumb: "#c9c4b8",
    offEdge: "rgba(255, 255, 255, 0.22)",
    cropEdge: "rgba(255, 255, 255, 0.16)",
    cropSurface: "rgba(16, 19, 26, 0.82)",
    optionInk: "#f6f2e8",
    thumbHalo: "0 0 12px rgba(239, 233, 216, 0.30)",
    railHeight: "6px",
    railThumb: "20px",
    cropHeight: "6px",
    cropThumb: "20px",
    switchWidth: "50px",
    switchHeight: "28px",
    switchThumb: "20px",
    switchInset: "4px",
    radioSize: "22px",
    radioDot: "10px",
    optionGap: "16px",
    radioGap: "14px",
    adjustButton: "38px",
    adjustRadius: "8px",
    adjustGap: "14px",
    sliderHit: "38px",
    pill: "999px",
    thin: "1px",
    focusGap: "2px",
  },
  ring: {
    line: "2px",
    offset: "2px",
    glow: "0 0 0 1px rgba(239, 233, 216, 0.28)",
  },
  effect: { backdrop: "blur(18px)" },
  glass: {
    panel: "rgba(12, 13, 18, 0.78)",
    control: "rgba(14, 15, 20, 0.74)",
    elevated: "rgba(16, 17, 23, 0.92)",
    opaque: "#0e121a",
    recessed: "rgba(8, 9, 13, 0.42)",
    border: "rgba(255, 255, 255, 0.11)",
    divider: "rgba(255, 255, 255, 0.07)",
    blurPanel: "blur(20px)",
    blurControl: "blur(14px)",
  },
  type: {
    xs: "15px",
    sm: "17px",
    md: "19px",
    lg: "21px",
    xl: "25px",
    display: "30px",
    hero: "38px",
  },
  ink: {
    primary: "#f6f2e8",
    secondary: "#d6cfc2",
    muted: "#a8a296",
    quiet: "#7d786e",
    inverse: "#111113",
    gold: "#e2c489",
    goldBright: "#f2deb0",
    ivory: "#efe9d8",
    ivoryHover: "#f7f2e6",
  },
  status: {
    successInk: "#9bcba7",
    successFill: "rgba(116, 179, 130, 0.16)",
    successBorder: "rgba(116, 179, 130, 0.32)",
    liveInk: "#6ee7b7",
    liveFill: "rgba(110, 231, 183, 0.12)",
    liveBorder: "rgba(110, 231, 183, 0.34)",
    dangerInk: "#e2a29e",
    dangerFill: "rgba(196, 102, 98, 0.16)",
    dangerBorder: "rgba(196, 102, 98, 0.32)",
    warningInk: "#f2c97d",
    warningFill: "rgba(242, 201, 125, 0.14)",
    warningBorder: "rgba(242, 201, 125, 0.34)",
    infoInk: "#a8d4ff",
    infoFill: "rgba(110, 178, 245, 0.12)",
    infoBorder: "rgba(144, 200, 255, 0.36)",
  },
  chrome: {
    hover: "rgba(255, 255, 255, 0.045)",
    selected: "rgba(255, 255, 255, 0.09)",
    selectedBorder: "rgba(239, 233, 216, 0.45)",
    scrollbar: "#6f695c",
  },
  radius: {
    sm: "6px",
    md: "10px",
    lg: "14px",
    xl: "18px",
    pill: "999px",
  },
  shadow: {
    card: "0 14px 36px rgba(0, 0, 0, 0.42)",
    panel: "0 20px 48px rgba(0, 0, 0, 0.46)",
    modal: "0 28px 72px rgba(0, 0, 0, 0.70)",
  },
  // Long-form documents use a denser reading scale than application controls.
  document: {
    title: "30px",
    compactTitle: "25px",
    compactHeading: "17.5px",
    tab: "16px",
    body: "14px",
    note: "13.5px",
    outline: "13px",
    label: "11px",
    headingInk: "#e6cfa0",
    accent: "#d7b77c",
    summaryFill: "rgba(12, 16, 23, 0.48)",
    quoteFill: "rgba(10, 14, 20, 0.72)",
    tabRadius: "8px",
    markerRadius: "2px",
  },
});

/** Shell surfaces sampled from the approved desktop references. */
export const shellTokens = {
  ground: "#070d14",
  ink: "#f6e9d3",
  active: "#ffe8b9",
  line: "#f4da98",
  glow: "#e8c072",
  headerEdge: "rgba(248, 234, 204, 0.18)",
  divider: "rgba(248, 234, 204, 0.16)",
  avatarEdge: "rgba(232, 196, 122, 0.72)",
  headerHeight: "82px",
  railWidth: "260px",
  stagePadTop: "36px",
  stagePadInline: "40px",
  compactBar: "80px",
  serif: controlTokens.font.display,
  sans: controlTokens.font.face,
} as const;

/**
 * Canonical visual tokens for every Two-Tone Split Stage preview dialog
 * (Account settings, Market listings, New listing, Place bid, SplitStageDialog).
 * Left pane: deep charcoal-obsidian chamber (#10131a) with ambient artwork backdrop.
 * Right pane: lighter smoked-obsidian controls surface (#191d27) for crisp legibility.
 */
export const splitStageTokens = {
  shellBg: "#191d27",
  shellBorder: "rgba(255, 255, 255, 0.11)",
  shellRadius: "16px",
  shellShadow: "0 28px 72px rgba(0, 0, 0, 0.72)",
  paneDivider: "rgba(255, 255, 255, 0.08)",
  showcaseBg: "#10131a",
  showcaseFallbackBg:
    "radial-gradient(ellipse 85% 68% at 50% 34%, rgba(28, 35, 48, 0.90), #10131a 76%)",
  controlsBg: "#191d27",
} as const;

const t = controlTokens;
const topBevel = "inset 0 1px 0 rgba(255, 255, 255, 0.06)";
const focus = {
  outline: `${t.ring.line} solid ${t.color.focus}`,
  outlineOffset: t.ring.offset,
};

const base = style({
  boxSizing: "border-box",
  minWidth: 0,
  height: t.size.control,
  WebkitFontSmoothing: "antialiased",
  fontFamily: t.font.face,
  fontSize: t.font.size,
  fontWeight: 500,
  lineHeight: 1.15,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.color.ink,
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.size.radius,
  boxShadow: `${topBevel}, 0 6px 18px rgba(0, 0, 0, 0.28)`,
});

/**
 * Standardized pointer-tracking blue radial sheen for primary and secondary
 * pill buttons across Spellwake. Zero vertical lift on hover.
 */
export const buttonSpotlight = style({
  position: "relative",
  isolation: "isolate",
  overflow: "hidden",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      borderRadius: "inherit",
      pointerEvents: "none",
      opacity: 0,
      background:
        /* token-allow: pointer-tracked ice-blue radial button hover spotlight */
        "radial-gradient(150px circle at var(--spot-x, 50%) var(--spot-y, 50%), rgba(125, 211, 252, 0.24), transparent 72%)",
      transition: `opacity ${feedbackTransition}`,
    },
    "&:enabled:hover::before": { opacity: 1 },
  },
});

export const buttonBase = style([
  base,
  {
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    gap: t.space.sm,
    paddingInline: t.space.lg,
    borderRadius: "999px",
    cursor: "pointer",
    userSelect: "none",
    WebkitUserSelect: "none",
    letterSpacing: "0.005em",
    "@media": {
      [standardMotion]: {
        transition: `transform ${feedbackTransition}, background-color ${feedbackTransition}, border-color ${feedbackTransition}, box-shadow ${feedbackTransition}, opacity ${feedbackTransition}`,
        selectors: {
          "&:enabled:active:not([aria-haspopup='menu'])": {
            transform: "scale(.98)",
          },
        },
      },
    },
    selectors: {
      "&:enabled:hover": {
        backgroundColor: t.glass.elevated,
        borderColor: "rgba(255, 255, 255, 0.22)",
      },
      "&:enabled:active": { backgroundColor: t.glass.opaque },
      "&:focus-visible": focus,
      "&:disabled": { opacity: 0.42, cursor: "default" },
      '&:disabled[aria-busy="true"]': { opacity: 0.86, cursor: "progress" },
    },
  },
]);

export const button = style([
  buttonBase,
  buttonSpotlight,
  {
    selectors: {
      "&:enabled:hover": {
        backgroundColor: t.glass.elevated,
        borderColor: "rgba(186, 230, 253, 0.34)",
        boxShadow: `${topBevel}, 0 10px 24px rgba(0, 0, 0, 0.38), 0 0 18px rgba(125, 211, 252, 0.12)`,
      },
    },
  },
]);

export const tertiaryButton = style([
  buttonBase,
  {
    boxShadow: "none",
    selectors: {
      "&:enabled:hover": {
        backgroundColor: t.glass.elevated,
        borderColor: "rgba(255, 255, 255, 0.22)",
        boxShadow: "none",
      },
    },
  },
]);

export const emphasis = style({
  color: "#14120e",
  fontWeight: 600,
  backgroundColor: t.color.primaryFill,
  borderColor: "#efe9d8",
  boxShadow: "0 8px 22px rgba(0, 0, 0, 0.34)",
  selectors: {
    "&:enabled:hover": {
      backgroundColor: "#f7f3e8",
      borderColor: "#f7f3e8",
      boxShadow: "0 10px 26px rgba(0, 0, 0, 0.40)",
    },
  },
});

export const headerButton = style({
  paddingInline: t.space.md,
  gap: t.space.sm,
  height: t.size.compact,
  fontSize: t.font.small,
  backgroundColor: t.color.headerFill,
  borderColor: t.color.edge,
  color: t.color.ink,
});

export const formButton = style({ borderColor: t.color.formEdge });

export const formPrimary = style({
  backgroundColor: t.color.primaryFill,
  borderColor: "#efe9d8",
  color: "#14120e",
  fontWeight: 600,
  boxShadow: "0 8px 22px rgba(0, 0, 0, 0.34)",
  selectors: {
    "&:enabled:hover": {
      backgroundColor: "#f7f3e8",
      borderColor: "#f7f3e8",
    },
  },
});

export const compactFormButton = style({
  height: t.size.compactAction,
  fontSize: t.font.small,
  paddingInline: t.space.md,
});

export const compactField = style({ height: t.size.compact });

export const toolbarFrame = style({
  height: "48px",
  minHeight: "48px",
  borderRadius: t.radius.md,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.glass.border,
  fontSize: t.type.md,
  boxShadow: "none",
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});

export const filtersButton = style([
  tertiaryButton,
  {
    height: "48px",
    minHeight: "48px",
    paddingInline: "16px",
    gap: "8px",
    fontSize: t.type.md,
    lineHeight: 1,
    whiteSpace: "nowrap",
    selectors: {
      '&[aria-expanded="true"]': {
        backgroundColor: t.glass.elevated,
        borderColor: t.chrome.selectedBorder,
        color: t.ink.primary,
      },
    },
    "@media": {
      "(pointer: coarse)": { minHeight: "44PX" },
    },
  },
]);

export const filtersButtonIcon = style({
  width: "16px",
  height: "16px",
  flexShrink: 0,
});

export const filtersButtonCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "24px",
  padding: "0 7px",
  borderRadius: t.radius.pill,
  backgroundColor: "rgba(239, 233, 216, 0.14)",
  color: t.ink.primary,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});

export const icon = style({
  display: "inline-flex",
  flexShrink: 0,
  alignItems: "center",
  justifyContent: "center",
  lineHeight: 0,
});

globalStyle(`${icon} svg`, {
  width: t.size.icon,
  height: t.size.icon,
  strokeWidth: 1.8,
  display: "block",
});

globalStyle(`${icon}[data-size="compact"] svg`, {
  width: "16px",
  height: "16px",
});

globalStyle(`${icon} img`, {
  display: "block",
});

const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  "@media": {
    "(prefers-reduced-motion: no-preference)": {
      animation: `${spin} 0.85s linear infinite`,
    },
  },
});

export const buttonContentHidden = style({
  visibility: "hidden",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "inherit",
});

export const buttonCenterSpinner = style({
  position: "absolute",
  inset: 0,
  display: "grid",
  placeItems: "center",
  pointerEvents: "none",
});

globalStyle(`${buttonCenterSpinner} svg`, {
  width: t.size.icon,
  height: t.size.icon,
  strokeWidth: 1.8,
});

export const field = style({
  minWidth: 0,
  display: "grid",
  gap: "8px",
  fontFamily: t.font.face,
  color: t.color.ink,
});

export const label = style({
  fontSize: "16.5px",
  fontWeight: 500,
  lineHeight: 1.25,
  color: t.color.muted,
});

export const hidden = style({
  position: "absolute",
  width: 1,
  height: 1,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});

export const frame = style([
  base,
  {
    display: "flex",
    alignItems: "center",
    gap: "12px",
    paddingInline: "16px",
    backgroundColor: t.glass.control,
    borderColor: t.glass.border,
    color: t.color.muted,
    boxShadow:
      "inset 0 2px 8px rgba(0, 0, 0, 0.42), 0 1px 0 rgba(255, 248, 228, 0.18)",
    "@media": {
      [standardMotion]: {
        transition: `box-shadow ${feedbackTransition}, border-color ${feedbackTransition}`,
      },
    },
    selectors: {
      "&:focus-within": {
        borderColor: t.color.goldEdge,
        boxShadow: `inset 0 2px 8px rgba(0, 0, 0, 0.42), ${t.ring.glow}`,
      },
      '&[data-disabled="true"]': { opacity: 0.48 },
    },
  },
]);

export const searchFrame = style({
  paddingInline: "16px",
  gap: "12px",
  borderColor: t.glass.border,
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});

export const headerFrame = style({
  height: t.size.compact,
  backgroundColor: t.color.headerField,
  fontSize: t.font.small,
  gap: "12px",
  color: t.color.gold,
});

export const input = style({
  minWidth: 0,
  flex: 1,
  width: "100%",
  height: "100%",
  padding: 0,
  border: 0,
  background: "transparent",
  outline: "none",
  color: t.color.ink,
  font: "inherit",
  "@media": { "(pointer: coarse)": { fontSize: "max(16PX, 1em)" } },
  selectors: {
    "&::placeholder": { color: t.color.hint, opacity: 1 },
    "&::-webkit-search-cancel-button": { WebkitAppearance: "none" },
  },
});

export const clear = style({
  display: "grid",
  placeItems: "center",
  height: "calc(100% - 12px)",
  width: "auto",
  aspectRatio: "1",
  flexShrink: 0,
  padding: 0,
  background: "transparent",
  color: t.color.muted,
  border: 0,
  borderRadius: "7px",
  cursor: "pointer",
  selectors: {
    "&:last-child": {
      marginInlineEnd: "-10px",
    },
    "&:focus-visible": focus,
    "&:hover": {
      color: t.color.ink,
      background: "rgba(255, 248, 232, 0.09)",
    },
  },
  "@media": {
    "(pointer: coarse)": {
      width: "44PX",
      height: "44PX",
      aspectRatio: "auto",
      marginBlock: "-8PX",
      marginInline: "-6PX",
    },
  },
});

globalStyle(`${clear} svg`, {
  display: "block",
});

export const hint = style({
  fontSize: t.font.hint,
  lineHeight: 1.38,
  color: t.color.hint,
});

export const errorText = style({ color: "#f6b6ae" });

export const trigger = style([
  base,
  {
    width: "100%",
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: t.space.sm,
    paddingInline: "18px",
    cursor: "pointer",
    userSelect: "none",
    WebkitUserSelect: "none",
    textAlign: "left",
    borderColor: t.glass.border,
    boxShadow: "none",
    selectors: {
      "&:hover": {
        backgroundColor: t.glass.elevated,
        borderColor: "rgba(255, 255, 255, 0.22)",
      },
      "&:focus-visible": focus,
      '&[data-state="open"]': {
        borderColor: t.color.goldEdge,
        backgroundColor: t.glass.elevated,
      },
      '&[data-variant="toolbar"]': {
        height: "48px",
        minHeight: "48px",
        paddingBlock: 0,
        borderRadius: t.radius.pill,
        fontSize: t.type.md,
        lineHeight: 1,
      },
      '&[data-size="compact"]': {
        height: t.size.compactAction,
        paddingInline: "14px",
        borderRadius: t.size.radius,
        fontSize: t.font.small,
      },
      "&:disabled": { opacity: 0.46, cursor: "default" },
    },
  },
]);

export const triggerLabel = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const caret = style({
  color: t.color.muted,
  display: "inline-flex",
});

export const popup = style({
  transformOrigin: "var(--radix-select-content-transform-origin)",
  zIndex: 1100,
  pointerEvents: "auto",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  width: "var(--radix-select-trigger-width)",
  maxHeight: "min(320px, var(--radix-select-content-available-height, 320px))",
  overflow: "hidden",
  padding: "6px",
  borderRadius: "12px",
  border: `1px solid ${t.color.headerEdge}`,
  WebkitFontSmoothing: "antialiased",
  backgroundColor: t.glass.opaque,
  color: t.color.ink,
  fontFamily: t.font.face,
  fontSize: t.font.size,
  boxShadow: `${topBevel}, 0 24px 60px rgba(0, 0, 0, 0.66)`,
});

export const viewport = style({
  paddingBlock: "2px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
});

export const option = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  minHeight: t.size.row,
  paddingInline: "14px",
  gap: t.space.sm,
  borderRadius: "8px",
  outline: "none",
  cursor: "pointer",
  whiteSpace: "nowrap",
  userSelect: "none",
  WebkitUserSelect: "none",
  color: t.color.ink,
  selectors: {
    '&[data-size="compact"]': {
      minHeight: "38px",
      padding: "0 12px",
      fontSize: t.font.small,
      whiteSpace: "nowrap",
    },
    '&[data-state="checked"]': {
      background: t.color.emphasis,
      color: "#f6f2e8",
      fontWeight: 600,
    },
    "&[data-highlighted]": { background: t.color.highlight },
    "&[data-disabled]": { opacity: 0.45, cursor: "default" },
  },
});

/**
 * Canonical tapered hairline cut tokens for internal dividers across Spellwake.
 * Prefer these over raw `1px solid` borders inside cards, inspectors, modals,
 * drawers, and ledgers so every internal separation fades cleanly at its ends.
 */
export const dividerTop = style({
  position: "relative",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const dividerBottom = style({
  position: "relative",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      bottom: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const dividerBottomUnlessLast = style([
  dividerBottom,
  {
    selectors: {
      "&:last-child::after": { display: "none" },
    },
  },
]);

export const dividerLeft = style({
  position: "relative",
  selectors: {
    "&::before": {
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
});

export const dividerRight = style({
  position: "relative",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "2px",
      bottom: "2px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
});

export const dividerLineHorizontal = style({
  display: "block",
  width: "100%",
  height: "1px",
  flexShrink: 0,
  border: 0,
  margin: 0,
  background: dividerTokens.cutX,
  selectors: {
    '&[data-tone="accent"]': {
      background: dividerTokens.cutAccentX,
    },
  },
});

export const dividerLineVertical = style({
  display: "block",
  width: "1px",
  alignSelf: "stretch",
  flexShrink: 0,
  background: dividerTokens.cutY,
  selectors: {
    '&[data-tone="accent"]': {
      background: dividerTokens.cutAccentY,
    },
  },
});

export const selectSearchRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "8px",
  padding: "6px 10px 8px",
  marginBottom: "4px",
  color: t.ink.muted,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const selectSearchInput = style({
  width: "100%",
  minWidth: 0,
  border: 0,
  outline: "none",
  background: "transparent",
  color: t.ink.primary,
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  "@media": { "(pointer: coarse)": { fontSize: `max(16PX, ${t.type.sm})` } },
  selectors: {
    "&::placeholder": {
      color: t.ink.quiet,
    },
  },
});

export const selectEmpty = style({
  padding: "12px 14px",
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  textAlign: "center",
});
