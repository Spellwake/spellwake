import { createThemeContract, assignVars, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";
const f = createThemeContract({
  secondaryInk: null,
  panelFill: null,
  panelEdge: null,
  titleSize: null,
  copySize: null,
  noticeSize: null,
  surface: null,
  rim: null,
  symbol: null,
});
export const theme = style({
  vars: assignVars(f, {
    secondaryInk: t.color.muted,
    panelFill: t.color.surface,
    panelEdge: t.color.edge,
    titleSize: "24px",
    copySize: "18px",
    noticeSize: "17.5px",
    surface: t.color.menu,
    rim: t.color.headerEdge,
    symbol: t.color.ink,
  }),
  fontFamily: t.font.face,
  color: t.color.ink,
});
export const empty = style({
  fontFamily: t.font.face,
  textAlign: "center",
  display: "grid",
  placeItems: "center",
  gap: "10px",
  maxWidth: "100%",
  overflowWrap: "anywhere",
});

export const loupeStage = style({
  position: "relative",
  width: "144px",
  height: "126px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const loupeCardBack = style({
  position: "absolute",
  width: "66px",
  height: "90px",
  borderRadius: "8px",
  border: "1px solid rgba(246, 233, 211, 0.14)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.72) 0%, rgba(14, 18, 26, 0.86) 100%)",
  transform: "translate(10px, 3px) rotate(7deg)",
  boxShadow: "0 10px 26px rgba(0, 0, 0, 0.42)",
});

export const loupeCardFront = style({
  position: "relative",
  width: "70px",
  height: "94px",
  borderRadius: "8px",
  padding: "7px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  border: "1px solid rgba(246, 233, 211, 0.24)",
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.88) 0%, rgba(16, 20, 29, 0.95) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.52)",
  transform: "translate(-7px, -2px) rotate(-5deg)",
});

export const loupeCardArt = style({
  flex: "0 0 40px",
  borderRadius: "4px",
  border: "1px solid rgba(246, 233, 211, 0.11)",
  background:
    "linear-gradient(135deg, rgba(232, 196, 122, 0.15) 0%, rgba(126, 184, 240, 0.09) 55%, rgba(16, 20, 29, 0.42) 100%)",
});

export const loupeCardLine = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.22)",
  width: "100%",
});

export const loupeCardLineShort = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.13)",
  width: "66%",
});

export const loupeGlass = style({
  position: "absolute",
  zIndex: 2,
  width: "54px",
  height: "54px",
  transform:
    "translate3d(var(--loupe-x, 22px), var(--loupe-y, 13px), 0) rotate(var(--loupe-rot, 0deg))",
  willChange: "transform",
});

export const loupeLens = style({
  position: "relative",
  zIndex: 2,
  width: "54px",
  height: "54px",
  borderRadius: "50%",
  boxSizing: "border-box",
  border: "2.25px solid rgba(246, 233, 211, 0.58)",
  background:
    "radial-gradient(circle at 30% 28%, rgba(255, 250, 238, 0.24) 0%, rgba(255, 255, 255, 0.05) 42%, rgba(12, 16, 24, 0.16) 100%)",
  backdropFilter: "blur(4px) brightness(1.26) contrast(1.08) saturate(1.2)",
  WebkitBackdropFilter:
    "blur(4px) brightness(1.26) contrast(1.08) saturate(1.2)",
  boxShadow:
    "inset 0 1.5px 2.5px rgba(255, 252, 242, 0.38), inset 0 -2px 6px rgba(0, 0, 0, 0.28), 0 10px 24px rgba(0, 0, 0, 0.54)",
});

export const loupeHandle = style({
  position: "absolute",
  zIndex: 1,
  left: "50%",
  top: "50%",
  width: "7px",
  height: "22px",
  marginLeft: "-3.5px",
  borderRadius: "0 0 999px 999px",
  transformOrigin: "3.5px 0px",
  transform: "rotate(-45deg) translateY(25px)",
  background:
    "linear-gradient(180deg, rgba(246, 233, 211, 0.68) 0%, rgba(168, 156, 134, 0.46) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 252, 242, 0.45), 0 5px 12px rgba(0, 0, 0, 0.48)",
});

/* Search-prompt illustration: fanned 3-card catalogue + frosted search bar */

export const searchStage = style({
  position: "relative",
  width: "152px",
  height: "126px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

const searchCardBase = {
  position: "absolute",
  width: "58px",
  height: "82px",
  borderRadius: "8px",
  border: "1px solid rgba(246, 233, 211, 0.16)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.78) 0%, rgba(14, 18, 26, 0.90) 100%)",
  boxShadow: "0 10px 26px rgba(0, 0, 0, 0.44)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
} as const;

export const searchCardLeft = style({
  ...searchCardBase,
  transform: "translate(-26px, 2px) rotate(-14deg)",
  selectors: {
    [`${searchStage}:hover &`]: {
      transform: "translate(-32px, 1px) rotate(-18deg)",
    },
  },
});

export const searchCardRight = style({
  ...searchCardBase,
  transform: "translate(26px, 2px) rotate(14deg)",
  selectors: {
    [`${searchStage}:hover &`]: {
      transform: "translate(32px, 1px) rotate(18deg)",
    },
  },
});

export const searchCardCenter = style({
  position: "relative",
  zIndex: 1,
  width: "64px",
  height: "88px",
  borderRadius: "8px",
  padding: "6px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  border: "1px solid rgba(246, 233, 211, 0.25)",
  background:
    "linear-gradient(165deg, rgba(38, 46, 62, 0.90) 0%, rgba(16, 20, 29, 0.96) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.54)",
  transform: "translateY(-6px)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${searchStage}:hover &`]: {
      transform: "translateY(-10px)",
    },
  },
});

export const searchCardArt = style({
  flex: "0 0 38px",
  borderRadius: "4px",
  border: "1px solid rgba(246, 233, 211, 0.12)",
  background:
    "linear-gradient(135deg, rgba(126, 184, 240, 0.16) 0%, rgba(232, 196, 122, 0.14) 58%, rgba(16, 20, 29, 0.42) 100%)",
});

export const searchCardLine = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.22)",
  width: "100%",
});

export const searchCardLineShort = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.13)",
  width: "62%",
});

export const searchPill = style({
  position: "absolute",
  zIndex: 2,
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  width: "106px",
  height: "28px",
  padding: "0 10px",
  boxSizing: "border-box",
  borderRadius: "999px",
  border: "1px solid rgba(246, 233, 211, 0.44)",
  background:
    "linear-gradient(180deg, rgba(32, 38, 52, 0.72) 0%, rgba(15, 19, 28, 0.84) 100%)",
  backdropFilter: "blur(6px) brightness(1.18) saturate(1.15)",
  WebkitBackdropFilter: "blur(6px) brightness(1.18) saturate(1.15)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 250, 236, 0.28), 0 10px 24px rgba(0, 0, 0, 0.56)",
  transform:
    "translate3d(var(--search-x, 0px), var(--search-y, 26px), 0) rotate(var(--search-rot, 0deg))",
  willChange: "transform",
});

export const searchPillIcon = style({
  position: "relative",
  width: "11px",
  height: "11px",
  flexShrink: 0,
  borderRadius: "50%",
  border: "1.75px solid rgba(242, 222, 176, 0.85)",
  boxSizing: "border-box",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      right: "-3px",
      bottom: "-3px",
      width: "4px",
      height: "1.75px",
      borderRadius: "999px",
      background: "rgba(242, 222, 176, 0.85)",
      transform: "rotate(45deg)",
    },
  },
});

export const searchPillBars = style({
  display: "flex",
  alignItems: "center",
  gap: "5px",
  flex: 1,
});

export const searchPillBar = style({
  height: "3.5px",
  width: "42px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.36)",
});

export const searchPillBarShort = style({
  height: "3.5px",
  width: "16px",
  borderRadius: "999px",
  background: "rgba(186, 230, 253, 0.34)",
});
export const panel = style({
  width: "100%",
  minHeight: "160px",
  padding: "24px",
  border: `1px solid ${f.panelEdge}`,
  borderRadius: "14px",
  background: f.panelFill,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  boxShadow:
    "inset 0 1px 0 rgba(250, 238, 214, 0.16), 0 12px 32px rgba(0, 0, 0, 0.36)",
  alignContent: "center",
});
export const title = style({
  margin: 0,
  fontFamily: '"Lora", Georgia, serif',
  fontSize: f.titleSize,
  fontWeight: 500,
  lineHeight: 1.2,
});
export const description = style({
  color: f.secondaryInk,
  margin: 0,
  fontSize: f.copySize,
  lineHeight: 1.2,
});
export const quiet = style({
  color: f.secondaryInk,
  fontFamily: t.font.display,
  fontStyle: "italic",
  fontSize: "18.5px",
  lineHeight: 1.35,
  margin: 0,
});
export const contained = style({
  margin: 0,
  color: "#e8deca",
  font: `italic 22px/1.25 ${t.font.display}`,
});
export const emptyAction = style({ marginTop: ".95em" });
export const host = style({ width: "100%", minWidth: 0, position: "relative" });
export const group = style({
  display: "grid",
  justifyItems: "end",
  gap: ".3em",
  width: "100%",
  minWidth: 0,
});
export const floating = style({
  position: "absolute",
  inset: "auto",
  bottom: 0,
  right: 0,
  margin: 0,
  padding: 0,
  border: 0,
  background: "transparent",
  overflow: "visible",
  pointerEvents: "none",
  color: "inherit",
  width: "100%",
  maxWidth: "none",
  selectors: { "&[popover]:not(:popover-open)": { display: "none" } },
  "@supports": {
    "(anchor-name: --notification-anchor)": {
      selectors: {
        "&[popover]": {
          position: "fixed",
          bottom: "anchor(bottom)",
          right: "anchor(right)",
          width: "anchor-size(width)",
          positionVisibility: "anchors-visible",
        },
      },
    },
  },
});
export const message = style({
  margin: 0,
  maxWidth: "100%",
  overflowWrap: "anywhere",
  boxSizing: "border-box",
});
export const toast = style({
  display: "flex",
  alignItems: "center",
  justifySelf: "end",
  gap: ".38em",
  minHeight: "2.25em",
  border: "1px solid",
  borderColor: "transparent",
  borderRadius: ".4em",
  background: `${f.surface} padding-box, ${f.rim} border-box`,
  boxShadow:
    "inset 0 1px 2px #ffffff0d, inset 0 -1px 2px #0004, 0 2px 4px #0007",
  "@media": {
    "(forced-colors: active)": {
      background: "Canvas",
      color: "CanvasText",
      borderColor: "CanvasText",
      boxShadow: "none",
    },
  },
  padding: ".28em .58em",
  color: t.color.ink,
  fontSize: f.noticeSize,
  lineHeight: 1.2,
  pointerEvents: "auto",
});
export const success = style({
  vars: {
    [f.surface]:
      "linear-gradient(177deg, #2f4131, #17251e 23%, #15231d 71%, #1c2b21)",
    [f.rim]:
      "linear-gradient(174deg, #a0a478, #738453 40%, #677d4e 74%, #899a67)",
    [f.symbol]: "#edebb7",
  },
  borderRadius: ".85em",
});
export const warning = style({
  width: "min(100%, 18em)",
  fontSize: "1.07em",
  minHeight: "2.3em",
  vars: {
    [f.surface]:
      "linear-gradient(172deg, #363025, #25241f 21%, #201f1b 72%, #29261f)",
    [f.rim]:
      "linear-gradient(165deg, #cba66d, #ac8a59 48%, #94734c 80%, #bf995f)",
    [f.symbol]: "#e7b962",
  },
  borderRadius: ".85em",
});
export const dismissible = style({ minWidth: "min(100%, 15.5em)" });
export const icon = style({
  color: f.symbol,
  flex: "0 0 auto",
  width: "1.3em",
  height: "1.3em",
  strokeWidth: 1.3,
});
export const close = style({
  display: "grid",
  placeItems: "center",
  marginInlineStart: "auto",
  width: "1.5em",
  height: "1.5em",
  flexShrink: 0,
  padding: 0,
  font: "inherit",
  color: "inherit",
  background: "transparent",
  border: 0,
  borderRadius: ".25em",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: 1,
    },
    "&:hover": { background: t.color.emphasis },
  },
  "@media": {
    // A finger needs 44 real pixels; the negative margin keeps the toast's own size.
    "(pointer: coarse)": {
      width: "44PX",
      height: "44PX",
      marginBlock: "-10PX",
      marginInlineEnd: "-10PX",
    },
    [standardMotion]: {
      transition: `transform ${feedbackTransition}`,
      selectors: { "&:active": { transform: "scale(.92)" } },
    },
  },
});
export const inline = style({ justifySelf: "center", textAlign: "center" });
export const srOnly = style({
  position: "absolute",
  width: 1,
  height: 1,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});
