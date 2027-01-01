import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTop,
} from "../controls.css";
import { settleTransition, standardMotion } from "../control-motion";

const glassDialogSurface = {
  background: t.glass.elevated,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  border: `1px solid ${t.glass.border}`,
  boxShadow: "0 28px 72px rgba(0, 0, 0, 0.68)",
  color: t.color.ink,
  fontFamily: t.font.face,
  WebkitFontSmoothing: "antialiased" as const,
};

export const dialog = style({
  ...glassDialogSurface,
  boxSizing: "border-box",
  width: "560px",
  maxWidth: "calc(100% - 24px)",
  maxHeight: "calc(100% - 24px)",
  margin: "auto",
  padding: 0,
  overflow: "hidden",
  borderRadius: "16px",
  selectors: {
    "&[open]": { display: "flex", flexDirection: "column" },
    "&:modal": { overscrollBehavior: "contain" },
    "&[data-size=compact]": { width: "440px" },
    "&[data-size=wide]": { width: "1080px" },
    "&::backdrop": {
      background: "rgba(6, 9, 14, 0.62)",
      backdropFilter: "blur(6px)",
      overflow: "hidden",
      overscrollBehavior: "contain",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `opacity ${settleTransition}, translate ${settleTransition}`,
      "@starting-style": { opacity: 0, translate: "0 8px" },
    },
  },
});

export const head = style([
  dividerBottom,
  {
    flexShrink: 0,
    display: "flex",
    alignItems: "flex-start",
    flexWrap: "nowrap",
    gap: "12px 14px",
    padding: "20px 22px 16px",
    selectors: {
      '&[data-close-side="start"]': { flexDirection: "row-reverse" },
      '[data-chrome="bare"] > &': {
        position: "absolute",
        zIndex: 1,
        insetBlockStart: "12px",
        insetInlineEnd: "12px",
        margin: 0,
        padding: 0,
        border: 0,
      },
      '[data-chrome="bare"] > &::after': {
        display: "none",
      },
    },
  },
]);

export const headTitle = style({
  flex: "1 1 0%",
  minWidth: 0,
});

export const titleRow = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "8px 12px",
  minWidth: 0,
});

export const headEnd = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  marginLeft: "auto",
  flexShrink: 0,
  selectors: {
    [`${head}[data-close-side="start"] &`]: {
      marginLeft: 0,
      marginRight: "auto",
    },
  },
});

export const title = style({
  margin: 0,
  fontFamily: t.font.display,
  fontSize: "28px",
  fontWeight: 500,
  lineHeight: 1.2,
  letterSpacing: "-0.01em",
  outline: "none",
  selectors: {
    [`[data-chrome="bare"] > ${head} &`]: {
      position: "absolute",
      width: "1px",
      height: "1px",
      overflow: "hidden",
      clipPath: "inset(50%)",
      whiteSpace: "nowrap",
    },
  },
});

export const subtitle = style({
  margin: "5px 0 0",
  fontSize: "17px",
  color: t.color.muted,
});

export const close = style({
  appearance: "none",
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  width: "34px",
  height: "34px",
  padding: 0,
  border: "1px solid transparent",
  borderRadius: "8px",
  background: "rgba(255, 248, 232, 0.06)",
  color: t.color.muted,
  cursor: "pointer",
  "@media": {
    "(pointer: coarse)": { width: "44PX", height: "44PX" },
    [standardMotion]: {
      transition: `background-color ${settleTransition}, color ${settleTransition}`,
    },
    "(forced-colors: active)": { border: "1px solid ButtonText" },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(255, 248, 232, 0.12)",
      color: t.color.ink,
    },
    "&:focus-visible": {
      outline: "none",
      boxShadow: `0 0 0 2px ${t.color.focus}`,
    },
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

globalStyle(`${close} svg`, { width: "18px", height: "18px" });
globalStyle(`${head}[data-close-side="start"] > div`, { flex: 1, minWidth: 0 });

export const body = style({
  flex: "1 1 auto",
  minHeight: 0,
  overflow: "auto",
  overscrollBehavior: "contain",
  padding: "22px 26px",
  fontSize: "18.5px",
  lineHeight: 1.5,
  color: t.color.ink,
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: {
    "&::-webkit-scrollbar": {
      width: "6px",
      height: "6px",
    },
    "&::-webkit-scrollbar-track": {
      background: "transparent",
    },
    "&::-webkit-scrollbar-thumb": {
      background: t.chrome.scrollbar,
      borderRadius: t.radius.pill,
    },
  },
});

export const foot = style([
  dividerTop,
  {
    flexShrink: 0,
    display: "flex",
    flexWrap: "wrap",
    justifyContent: "flex-end",
    gap: "10px",
    padding: "14px 22px 18px",
  },
]);

export const drawerOverlay = style({
  position: "fixed",
  inset: 0,
  zIndex: 1000,
  background: "rgba(6, 9, 14, 0.62)",
  backdropFilter: "blur(6px)",
});

export const drawer = style({
  ...glassDialogSurface,
  boxSizing: "border-box",
  position: "fixed",
  insetInline: 0,
  bottom: 0,
  zIndex: 1000,
  display: "flex",
  flexDirection: "column",
  maxHeight: "calc(100dvh - 28PX)",
  paddingBottom: "env(safe-area-inset-bottom, 0px)",
  borderBottom: 0,
  borderRadius: "20px 20px 0 0",
  selectors: {
    "&&&": { width: "100%", maxWidth: "100%" },
    "&:focus-visible": { outline: "none" },
  },
});

export const drawerHandle = style({
  flexShrink: 0,
  alignSelf: "center",
  width: "44PX",
  height: "5PX",
  marginTop: "10PX",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.28)",
  "@media": {
    "(forced-colors: active)": { background: "CanvasText" },
  },
});
